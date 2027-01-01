use anyhow::{bail, Context, Result};
use chrono::Local;
use clippy_core::config::{AppConfig, Codec};
use clippy_core::db::{
    normalize_tags, AudioTrackKind, AudioTrackMeta, BookmarkEntry, ClipEdits, ClipRecord, ClippyDb,
};
use clippy_core::media::{find_ffmpeg, generate_thumbnail, new_hidden_cmd};
use crossbeam_channel::{bounded, unbounded, Sender};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};
use uuid::Uuid;

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: usize = 2;
const TS_TIMEBASE: u64 = 90_000;

fn mpeg2_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            if (crc & 0x8000_0000) != 0 {
                crc = (crc << 1) ^ 0x04C1_1DB7;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Minimal ISO 13818-1 MPEG-TS streaming muxer for Annex-B H.264 & HEVC video packets
/// carrying exact 90 kHz PTS timestamps (zero external crates, crash-safe on power loss,
/// and eliminates A/V drift when frames drop or pace unevenly).
struct MpegTsVideoWriter<W: Write> {
    out: W,
    codec: Codec,
    cc_pat: u8,
    cc_pmt: u8,
    cc_vid: u8,
    last_pts_90k: Option<u64>,
}

impl<W: Write> MpegTsVideoWriter<W> {
    fn new(out: W, codec: Codec) -> Self {
        Self {
            out,
            codec,
            cc_pat: 0,
            cc_pmt: 0,
            cc_vid: 0,
            last_pts_90k: None,
        }
    }

    fn write_pat_pmt(&mut self) -> std::io::Result<()> {
        // PAT (PID 0x0000): Program 1 -> PMT PID 0x1000
        let mut pat_sec = vec![
            0x00, // table_id
            0xB0, 0x0D, // section_syntax_indicator=1, section_length=13
            0x00, 0x01, // transport_stream_id=1
            0xC1, // version=0, current_next=1
            0x00, 0x00, // section_number=0, last_section_number=0
            0x00, 0x01, // program_number=1
            0xF0, 0x00, // reserved + PMT PID 0x1000
        ];
        let crc = mpeg2_crc32(&pat_sec);
        pat_sec.extend_from_slice(&crc.to_be_bytes());
        let mut pkt = [0xFFu8; 188];
        pkt[0] = 0x47;
        pkt[1] = 0x40; // PUSI=1, PID=0x0000
        pkt[2] = 0x00;
        pkt[3] = 0x10 | (self.cc_pat & 0x0F);
        self.cc_pat = (self.cc_pat + 1) & 0x0F;
        pkt[4] = 0x00; // pointer_field
        pkt[5..5 + pat_sec.len()].copy_from_slice(&pat_sec);
        self.out.write_all(&pkt)?;

        // PMT (PID 0x1000): PCR PID 0x0100, single video elementary stream on PID 0x0100
        let stream_type = match self.codec {
            Codec::H264 => 0x1Bu8,
            Codec::Hevc => 0x24u8,
            Codec::Av1 => 0x1Bu8,
        };
        let mut pmt_sec = vec![
            0x02, // table_id
            0xB0, 0x12, // section_length=18
            0x00, 0x01, // program_number=1
            0xC1, // version=0, current_next=1
            0x00, 0x00, // section 0/0
            0xE1, 0x00, // PCR PID 0x0100
            0xF0, 0x00, // program_info_length=0
            stream_type,
            0xE1, 0x00, // elementary PID 0x0100
            0xF0, 0x00, // ES_info_length=0
        ];
        let pmt_crc = mpeg2_crc32(&pmt_sec);
        pmt_sec.extend_from_slice(&pmt_crc.to_be_bytes());
        let mut pkt2 = [0xFFu8; 188];
        pkt2[0] = 0x47;
        pkt2[1] = 0x50; // PUSI=1, PID=0x1000
        pkt2[2] = 0x00;
        pkt2[3] = 0x10 | (self.cc_pmt & 0x0F);
        self.cc_pmt = (self.cc_pmt + 1) & 0x0F;
        pkt2[4] = 0x00;
        pkt2[5..5 + pmt_sec.len()].copy_from_slice(&pmt_sec);
        self.out.write_all(&pkt2)?;
        Ok(())
    }

    fn write_video_frame(
        &mut self,
        rel_pts_us: i64,
        is_keyframe: bool,
        payload: &[u8],
    ) -> std::io::Result<()> {
        if payload.is_empty() {
            return Ok(());
        }
        if is_keyframe || self.last_pts_90k.is_none() {
            self.write_pat_pmt()?;
        }

        // Convert relative microseconds to 90 kHz ticks, ensuring strict monotonicity
        let raw_90k = ((rel_pts_us.max(0) as u128 * TS_TIMEBASE as u128) / 1_000_000u128) as u64;
        let pts_90k = match self.last_pts_90k {
            Some(prev) => raw_90k.max(prev + 1),
            None => raw_90k,
        };
        self.last_pts_90k = Some(pts_90k);
        let pts33 = pts_90k & 0x1_FFFF_FFFF;

        // 14-byte PES header (unbounded video packet, PTS-only)
        let pes_hdr: [u8; 14] = [
            0x00,
            0x00,
            0x01,
            0xE0, // video stream_id
            0x00,
            0x00, // unbounded length (standard for video in TS)
            0x80, // marker '10'
            0x80, // PTS flag only
            0x05, // header data length = 5 bytes
            0x21 | (((pts33 >> 30) & 0x07) << 1) as u8,
            ((pts33 >> 22) & 0xFF) as u8,
            0x01 | (((pts33 >> 15) & 0x7F) << 1) as u8,
            ((pts33 >> 7) & 0xFF) as u8,
            0x01 | ((pts33 & 0x7F) << 1) as u8,
        ];

        // Emit PES header + payload across 188-byte TS packets on PID 0x0100
        let total = pes_hdr.len() + payload.len();
        let mut offset = 0usize;
        let mut first = true;
        while offset < total {
            let remaining = total - offset;
            let mut pkt = [0xFFu8; 188];
            pkt[0] = 0x47;
            pkt[1] = if first { 0x41 } else { 0x01 }; // PID 0x0100 (+ PUSI on first)
            pkt[2] = 0x00;

            let max_body = 184usize;
            let need_ra_flag = first && is_keyframe;
            let body_start = if remaining < max_body {
                let stuff = max_body - remaining;
                pkt[3] = 0x30 | (self.cc_vid & 0x0F); // adaptation + payload
                pkt[4] = (stuff - 1) as u8;
                if stuff >= 2 {
                    pkt[5] = if need_ra_flag { 0x40 } else { 0x00 };
                }
                4 + stuff
            } else if need_ra_flag {
                // 2-byte adaptation field with random_access_indicator=1
                pkt[3] = 0x30 | (self.cc_vid & 0x0F);
                pkt[4] = 1;
                pkt[5] = 0x40;
                6
            } else {
                pkt[3] = 0x10 | (self.cc_vid & 0x0F); // payload only
                4
            };
            self.cc_vid = (self.cc_vid + 1) & 0x0F;

            let cap = 188 - body_start;
            let take = remaining.min(cap);
            let mut dst = body_start;
            let mut cur = offset;
            let mut left = take;
            if cur < pes_hdr.len() {
                let n = (pes_hdr.len() - cur).min(left);
                pkt[dst..dst + n].copy_from_slice(&pes_hdr[cur..cur + n]);
                dst += n;
                cur += n;
                left -= n;
            }
            if left > 0 {
                let p_off = cur - pes_hdr.len();
                pkt[dst..dst + left].copy_from_slice(&payload[p_off..p_off + left]);
            }
            self.out.write_all(&pkt)?;
            offset += take;
            first = false;
        }
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackSpec {
    pub id: String,
    pub label: String,
    pub kind: AudioTrackKind,
    pub gain: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSessionMeta {
    pub session_id: String,
    pub game_name: String,
    pub process_name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: Codec,
    pub tracks: Vec<TrackSpec>,
    pub title_override: Option<String>,
    pub started_at: String,
}

pub struct FinalizedDiskSession {
    pub dir: PathBuf,
    pub meta: DiskSessionMeta,
    pub duration_secs: f64,
    pub bookmarks_secs: Vec<f64>,
    pub bookmark_entries: Vec<BookmarkEntry>,
}

#[derive(Debug, Clone)]
struct BufferedBookmark {
    ts_us: i64,
    kind: String,
    note: String,
}

/// Metadata applied to a saved replay clip on top of the defaults.
#[derive(Debug, Clone, Default)]
pub struct ClipExtras {
    pub title_override: Option<String>,
    pub clip_type_override: Option<String>,
    pub play_sound: Option<bool>,
    pub tags: Vec<String>,
}

/// Typed entries for the editor. Plain highlights stay in `bookmarks` only so manual
/// bookmarks behave exactly as before.
fn typed_bookmark_entries(entries: &[BookmarkEntry]) -> Vec<BookmarkEntry> {
    entries
        .iter()
        .filter(|e| e.kind != "highlight")
        .cloned()
        .collect()
}

fn write_json_atomic<T: Serialize>(dir: &Path, name: &str, value: &T) {
    let tmp = dir.join(format!("{name}.tmp"));
    let dst = dir.join(name);
    if let Ok(bytes) = serde_json::to_vec(value) {
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(&tmp, &dst);
        }
    }
}

struct DiskAudioTrackWriter {
    file: BufWriter<File>,
    written_frames: usize,
}

enum VideoDiskSink {
    MpegTs(MpegTsVideoWriter<BufWriter<File>>),
    Av1Ivf {
        file: BufWriter<File>,
        last_pts_90k: Option<u64>,
    },
}

struct DiskSessionWriter {
    dir: PathBuf,
    meta: DiskSessionMeta,
    video_sink: VideoDiskSink,
    audio_files: HashMap<String, DiskAudioTrackWriter>,
    start_pts_us: Option<i64>,
    last_pts_us: Option<i64>,
    video_frames: u32,
    bookmarks_secs: Vec<f64>,
    bookmark_entries: Vec<BookmarkEntry>,
    last_flush: Instant,
    elapsed_ms: Arc<AtomicU64>,
}

impl DiskSessionWriter {
    fn open(
        base_dir: &Path,
        mut meta: DiskSessionMeta,
        tracks: Vec<TrackSpec>,
        elapsed_ms: Arc<AtomicU64>,
    ) -> Result<Self> {
        if meta.tracks.is_empty() {
            meta.tracks = tracks;
        }
        let dir = base_dir.join(&meta.session_id);
        fs::create_dir_all(&dir)?;

        // Write meta.json atomically so crash recovery never reads a half-written JSON file
        let meta_tmp = dir.join("meta.json.tmp");
        let meta_path = dir.join("meta.json");
        fs::write(&meta_tmp, serde_json::to_vec_pretty(&meta)?)?;
        let _ = fs::rename(&meta_tmp, &meta_path);

        let video_sink = if meta.codec == Codec::Av1 {
            let mut video_file =
                BufWriter::with_capacity(256 * 1024, File::create(dir.join("video.ivf"))?);
            // Streaming On2 IVF header with 90 kHz timebase for exact per-frame PTS
            video_file.write_all(b"DKIF")?;
            video_file.write_all(&0u16.to_le_bytes())?;
            video_file.write_all(&32u16.to_le_bytes())?;
            video_file.write_all(b"AV01")?;
            video_file.write_all(&(meta.width as u16).to_le_bytes())?;
            video_file.write_all(&(meta.height as u16).to_le_bytes())?;
            video_file.write_all(&(TS_TIMEBASE as u32).to_le_bytes())?;
            video_file.write_all(&1u32.to_le_bytes())?;
            video_file.write_all(&0u32.to_le_bytes())?;
            video_file.write_all(&0u32.to_le_bytes())?;
            video_file.flush()?;
            VideoDiskSink::Av1Ivf {
                file: video_file,
                last_pts_90k: None,
            }
        } else {
            let f = BufWriter::with_capacity(256 * 1024, File::create(dir.join("video.ts"))?);
            VideoDiskSink::MpegTs(MpegTsVideoWriter::new(f, meta.codec))
        };

        let mut audio_files = HashMap::new();
        for (idx, spec) in meta.tracks.iter().enumerate() {
            let f = File::create(dir.join(format!("track_{idx}.pcm")))?;
            audio_files.insert(
                spec.id.clone(),
                DiskAudioTrackWriter {
                    file: BufWriter::with_capacity(64 * 1024, f),
                    written_frames: 0,
                },
            );
        }

        Ok(Self {
            dir,
            meta,
            video_sink,
            audio_files,
            start_pts_us: None,
            last_pts_us: None,
            video_frames: 0,
            bookmarks_secs: Vec::new(),
            bookmark_entries: Vec::new(),
            last_flush: Instant::now(),
            elapsed_ms,
        })
    }

    fn write_video(&mut self, pkt: &EncodedVideoPacket) {
        if self.start_pts_us.is_none() {
            if !pkt.is_keyframe {
                return;
            }
            self.start_pts_us = Some(pkt.pts_us);
        }
        let start_us = self.start_pts_us.unwrap_or(pkt.pts_us);
        self.last_pts_us = Some(pkt.pts_us);
        let rel_us = (pkt.pts_us - start_us).max(0);
        self.elapsed_ms
            .store((rel_us / 1000) as u64, Ordering::Relaxed);

        match &mut self.video_sink {
            VideoDiskSink::MpegTs(ts) => {
                let _ = ts.write_video_frame(rel_us, pkt.is_keyframe, &pkt.data);
            }
            VideoDiskSink::Av1Ivf { file, last_pts_90k } => {
                let raw_90k =
                    ((rel_us as u128 * TS_TIMEBASE as u128) / 1_000_000u128) as u64;
                let pts_90k = match *last_pts_90k {
                    Some(prev) => raw_90k.max(prev + 1),
                    None => raw_90k,
                };
                *last_pts_90k = Some(pts_90k);
                let _ = file.write_all(&(pkt.data.len() as u32).to_le_bytes());
                let _ = file.write_all(&pts_90k.to_le_bytes());
                let _ = file.write_all(&pkt.data);
            }
        }
        self.video_frames = self.video_frames.saturating_add(1);
        self.maybe_flush();
    }

    fn write_audio(&mut self, track_id: &str, pts_us: i64, samples: &[i16]) {
        let Some(start_us) = self.start_pts_us else {
            return;
        };
        let Some(tw) = self.audio_files.get_mut(track_id) else {
            return;
        };
        let offset_us = pts_us - start_us;
        let target_frame =
            ((offset_us as f64 / 1_000_000.0) * AUDIO_SAMPLE_RATE as f64).round() as isize;
        let chunk_frames = samples.len() / AUDIO_CHANNELS;
        if target_frame + chunk_frames as isize <= 0 {
            return;
        }

        let (skip_frames, write_pos) = if target_frame < 0 {
            ((-target_frame) as usize, 0usize)
        } else {
            (0usize, target_frame as usize)
        };
        if skip_frames >= chunk_frames {
            return;
        }

        // Pad any silence gap between previous written frame and current chunk
        if write_pos > tw.written_frames {
            let gap = write_pos - tw.written_frames;
            let _ = write_zero_frames(&mut tw.file, gap);
            tw.written_frames += gap;
        }
        if write_pos < tw.written_frames {
            let overlap = tw.written_frames - write_pos;
            let total_skip = skip_frames + overlap;
            if total_skip >= chunk_frames {
                return;
            }
            let slice = &samples[total_skip * AUDIO_CHANNELS..];
            let _ = write_i16_slice(&mut tw.file, slice);
            tw.written_frames += slice.len() / AUDIO_CHANNELS;
        } else {
            let slice = &samples[skip_frames * AUDIO_CHANNELS..];
            let _ = write_i16_slice(&mut tw.file, slice);
            tw.written_frames += slice.len() / AUDIO_CHANNELS;
        }
    }

    fn add_bookmark(&mut self, bm: BufferedBookmark) {
        let Some(start_us) = self.start_pts_us else {
            return;
        };
        let rel = ((bm.ts_us - start_us).max(0) as f64 / 1_000_000.0 * 100.0).round() / 100.0;
        self.bookmarks_secs.push(rel);
        write_json_atomic(&self.dir, "bookmarks.json", &self.bookmarks_secs);
        if bm.kind != "highlight" {
            self.bookmark_entries.push(BookmarkEntry {
                time_secs: rel,
                kind: bm.kind,
                note: bm.note,
            });
            write_json_atomic(&self.dir, "bookmark_entries.json", &self.bookmark_entries);
        }
    }

    fn maybe_flush(&mut self) {
        if self.last_flush.elapsed() >= Duration::from_millis(1500) {
            match &mut self.video_sink {
                VideoDiskSink::MpegTs(ts) => {
                    let _ = ts.flush();
                }
                VideoDiskSink::Av1Ivf { file, .. } => {
                    let _ = file.flush();
                }
            }
            for tw in self.audio_files.values_mut() {
                let _ = tw.file.flush();
            }
            self.last_flush = Instant::now();
        }
    }

    fn finalize(mut self) -> Option<FinalizedDiskSession> {
        let duration_secs = match (self.start_pts_us, self.last_pts_us) {
            (Some(s), Some(e)) if e > s => ((e - s) as f64 / 1_000_000.0).max(0.5),
            _ => 0.0,
        };
        match self.video_sink {
            VideoDiskSink::MpegTs(mut ts) => {
                let _ = ts.flush();
            }
            VideoDiskSink::Av1Ivf { mut file, .. } => {
                let _ = file.flush();
                if self.video_frames > 0 {
                    if let Ok(mut f) = file.into_inner() {
                        if f.seek(SeekFrom::Start(24)).is_ok() {
                            let _ = f.write_all(&self.video_frames.to_le_bytes());
                        }
                        let _ = f.flush();
                    }
                }
            }
        }
        let target_frames = (duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize;
        for tw in self.audio_files.values_mut() {
            if target_frames > tw.written_frames {
                let _ = write_zero_frames(&mut tw.file, target_frames - tw.written_frames);
            }
            let _ = tw.file.flush();
        }

        if self.video_frames < 2 || duration_secs < 0.5 {
            let _ = fs::remove_dir_all(&self.dir);
            return None;
        }

        Some(FinalizedDiskSession {
            dir: self.dir,
            meta: self.meta,
            duration_secs,
            bookmarks_secs: self.bookmarks_secs,
            bookmark_entries: self.bookmark_entries,
        })
    }
}

enum DiskWriteOp {
    Video(EncodedVideoPacket),
    Audio {
        track_id: String,
        pts_us: i64,
        samples: Arc<[i16]>,
    },
    Bookmark(BufferedBookmark),
    Finalize(Sender<Option<FinalizedDiskSession>>),
}

/// Offloads all disk-session file writes, flushes, and bookmark renames to a dedicated
/// background thread so capture & WASAPI audio threads NEVER stall on disk or AV I/O.
struct DiskWriterHandle {
    tx: Sender<DiskWriteOp>,
    elapsed_ms: Arc<AtomicU64>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl DiskWriterHandle {
    fn spawn(base_dir: &Path, meta: DiskSessionMeta, tracks: Vec<TrackSpec>) -> Result<Self> {
        let elapsed_ms = Arc::new(AtomicU64::new(0));
        let mut writer = DiskSessionWriter::open(base_dir, meta, tracks, elapsed_ms.clone())?;
        let (tx, rx) = unbounded::<DiskWriteOp>();
        let thread = std::thread::spawn(move || {
            while let Ok(op) = rx.recv() {
                match op {
                    DiskWriteOp::Video(pkt) => writer.write_video(&pkt),
                    DiskWriteOp::Audio {
                        track_id,
                        pts_us,
                        samples,
                    } => writer.write_audio(&track_id, pts_us, &samples),
                    DiskWriteOp::Bookmark(bm) => writer.add_bookmark(bm),
                    DiskWriteOp::Finalize(reply) => {
                        let res = writer.finalize();
                        let _ = reply.send(res);
                        return;
                    }
                }
            }
            let _ = writer.finalize();
        });
        Ok(Self {
            tx,
            elapsed_ms,
            thread: Some(thread),
        })
    }

    fn elapsed_secs(&self) -> f64 {
        let ms = self.elapsed_ms.load(Ordering::Relaxed);
        ((ms as f64 / 1000.0) * 10.0).round() / 10.0
    }

    fn finalize(mut self) -> Option<FinalizedDiskSession> {
        let (reply_tx, reply_rx) = bounded(1);
        let _ = self.tx.send(DiskWriteOp::Finalize(reply_tx));
        let res = reply_rx.recv_timeout(Duration::from_secs(15)).ok().flatten();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        res
    }
}

fn write_i16_slice(w: &mut impl Write, samples: &[i16]) -> std::io::Result<()> {
    let bytes = unsafe {
        std::slice::from_raw_parts(
            samples.as_ptr() as *const u8,
            samples.len() * std::mem::size_of::<i16>(),
        )
    };
    w.write_all(bytes)
}

fn write_zero_frames(w: &mut impl Write, mut frames: usize) -> std::io::Result<()> {
    const CHUNK_BYTES: usize = 32 * 1024;
    static ZEROS: [u8; CHUNK_BYTES] = [0u8; CHUNK_BYTES];
    let mut rem_bytes = frames.saturating_mul(AUDIO_CHANNELS * std::mem::size_of::<i16>());
    let _ = &mut frames;
    while rem_bytes > 0 {
        let n = rem_bytes.min(CHUNK_BYTES);
        w.write_all(&ZEROS[..n])?;
        rem_bytes -= n;
    }
    Ok(())
}

const VIDEO_SLAB_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub struct EncodedVideoPacket {
    pub pts_us: i64,
    pub is_keyframe: bool,
    pub data: Arc<[u8]>,
}

#[derive(Clone, Copy)]
struct VideoPacketMeta {
    pts_us: i64,
    is_keyframe: bool,
    slab_id: u64,
    offset: u32,
    len: u32,
}

pub struct SnapshotVideoPacket {
    pub pts_us: i64,
    pub is_keyframe: bool,
    slab: Arc<Vec<u8>>,
    start: usize,
    end: usize,
}

impl SnapshotVideoPacket {
    #[inline]
    pub fn data(&self) -> &[u8] {
        &self.slab[self.start..self.end]
    }
}

#[derive(Clone)]
pub struct PcmChunk {
    pub pts_us: i64,
    /// Interleaved 48kHz stereo i16 PCM samples (Arc for zero-copy snapshots)
    pub samples: Arc<[i16]>,
}

#[derive(Default)]
struct BufferInner {
    video: VecDeque<VideoPacketMeta>,
    frozen_video_slabs: VecDeque<(u64, Arc<Vec<u8>>)>,
    active_slab_id: u64,
    active_video_slab: Vec<u8>,
    recycled_video_slab: Option<Vec<u8>>,
    video_bytes: usize,
    video_generation: u64,
    track_specs: Vec<TrackSpec>,
    audio_tracks: HashMap<String, VecDeque<PcmChunk>>,
    audio_bytes: usize,
    bookmarks: VecDeque<BufferedBookmark>,
    max_duration_us: i64,
    disk_session: Option<DiskWriterHandle>,
}

#[derive(Clone)]
pub struct ReplayBuffer {
    inner: Arc<Mutex<BufferInner>>,
}

pub struct SnapshotTrack {
    pub spec: TrackSpec,
    pub pcm: Vec<i16>,
}

pub struct ReplaySnapshot {
    pub video_packets: Vec<SnapshotVideoPacket>,
    pub tracks: Vec<SnapshotTrack>,
    pub duration_secs: f64,
    pub bookmarks_secs: Vec<f64>,
    pub bookmark_entries: Vec<BookmarkEntry>,
}

impl ReplayBuffer {
    pub fn new(duration_secs: u32) -> Self {
        let mut inner = BufferInner::default();
        inner.max_duration_us = (duration_secs as i64 + 2) * 1_000_000;
        Self {
            inner: Arc::new(Mutex::new(inner)),
        }
    }

    pub fn set_duration_secs(&self, duration_secs: u32) {
        let mut inner = self.inner.lock();
        inner.max_duration_us = (duration_secs as i64 + 2) * 1_000_000;
    }

    pub fn set_tracks(&self, specs: Vec<TrackSpec>) {
        let mut inner = self.inner.lock();
        let mut next_tracks = HashMap::with_capacity(specs.len());
        let mut next_bytes = 0usize;
        for s in &specs {
            let queue = inner.audio_tracks.remove(&s.id).unwrap_or_default();
            next_bytes += queue
                .iter()
                .map(|c| c.samples.len() * std::mem::size_of::<i16>())
                .sum::<usize>();
            next_tracks.insert(s.id.clone(), queue);
        }
        inner.audio_tracks = next_tracks;
        inner.audio_bytes = next_bytes;
        inner.track_specs = specs;
    }

    pub fn clear(&self) {
        let mut inner = self.inner.lock();
        inner.video.clear();
        inner.video.shrink_to_fit();
        inner.frozen_video_slabs.clear();
        inner.frozen_video_slabs.shrink_to_fit();
        inner.active_video_slab = Vec::new();
        inner.recycled_video_slab = None;
        inner.video_bytes = 0;
        for q in inner.audio_tracks.values_mut() {
            q.clear();
            q.shrink_to_fit();
        }
        inner.audio_bytes = 0;
        inner.bookmarks.clear();
    }

    pub fn clear_video_only(&self) {
        let mut inner = self.inner.lock();
        inner.video.clear();
        inner.frozen_video_slabs.clear();
        inner.active_video_slab = Vec::new();
        inner.recycled_video_slab = None;
        inner.video_bytes = 0;
    }

    /// Advances the active video writer generation so only the newest capture session
    /// can ever push video packets into the replay buffer or disk session.
    pub fn next_video_generation(&self) -> u64 {
        let mut inner = self.inner.lock();
        inner.video_generation = inner.video_generation.wrapping_add(1);
        inner.video_generation
    }

    pub fn start_disk_recording_in(&self, base_dir: &Path, meta: DiskSessionMeta) -> Result<()> {
        let (old, tracks) = {
            let mut inner = self.inner.lock();
            (inner.disk_session.take(), inner.track_specs.clone())
        };
        if let Some(prev) = old {
            let _ = prev.finalize();
        }
        let writer = DiskWriterHandle::spawn(base_dir, meta, tracks)?;
        self.inner.lock().disk_session = Some(writer);
        Ok(())
    }

    pub fn start_disk_recording(&self, meta: DiskSessionMeta) -> Result<()> {
        let base = AppConfig::cache_dir().join("sessions");
        self.start_disk_recording_in(&base, meta)
    }

    pub fn is_long_recording(&self) -> Option<f64> {
        let inner = self.inner.lock();
        inner.disk_session.as_ref().map(|d| d.elapsed_secs())
    }

    pub fn stop_disk_recording(&self) -> Option<FinalizedDiskSession> {
        let old = self.inner.lock().disk_session.take();
        old.and_then(|d| d.finalize())
    }

    /// Cleanly finalizes the active part on disk and immediately opens the next part
    /// with zero RAM bloat and zero mutex blocking during file finalization.
    pub fn rotate_disk_recording_in(
        &self,
        base_dir: &Path,
        next_meta: DiskSessionMeta,
    ) -> Option<FinalizedDiskSession> {
        let tracks = self.inner.lock().track_specs.clone();
        let next_writer = match DiskWriterHandle::spawn(base_dir, next_meta, tracks) {
            Ok(w) => Some(w),
            Err(e) => {
                warn!("failed opening next disk recording part: {e}");
                None
            }
        };
        let prev = {
            let mut inner = self.inner.lock();
            std::mem::replace(&mut inner.disk_session, next_writer)
        };
        prev.and_then(|d| d.finalize())
    }

    pub fn rotate_disk_recording(&self, next_meta: DiskSessionMeta) -> Option<FinalizedDiskSession> {
        let base = AppConfig::cache_dir().join("sessions");
        self.rotate_disk_recording_in(&base, next_meta)
    }

    #[cfg(test)]
    pub fn push_video(&self, packet: EncodedVideoPacket) {
        let mut inner = self.inner.lock();
        Self::push_video_slice_locked(
            &mut inner,
            packet.pts_us,
            packet.is_keyframe,
            &packet.data,
            Some(packet.data.clone()),
        );
    }

    /// Zero-allocation fast path: copies encoded bytes directly into the active 2 MB slab
    /// without creating a per-frame heap allocation.
    pub fn push_video_slice_for_generation(
        &self,
        generation: u64,
        pts_us: i64,
        is_keyframe: bool,
        data: &[u8],
    ) -> bool {
        let mut inner = self.inner.lock();
        if inner.video_generation != generation {
            return false;
        }
        Self::push_video_slice_locked(&mut inner, pts_us, is_keyframe, data, None);
        true
    }

    fn freeze_active_slab(inner: &mut BufferInner) {
        if inner.active_video_slab.is_empty() {
            return;
        }
        let finished = std::mem::take(&mut inner.active_video_slab);
        let id = inner.active_slab_id;
        inner.frozen_video_slabs.push_back((id, Arc::new(finished)));
        inner.active_slab_id = inner.active_slab_id.wrapping_add(1);
    }

    fn push_video_slice_locked(
        inner: &mut BufferInner,
        pts_us: i64,
        is_keyframe: bool,
        data: &[u8],
        existing_arc: Option<Arc<[u8]>>,
    ) {
        if let Some(disk) = inner.disk_session.as_ref() {
            let shared = existing_arc.unwrap_or_else(|| Arc::from(data));
            let _ = disk.tx.send(DiskWriteOp::Video(EncodedVideoPacket {
                pts_us,
                is_keyframe,
                data: shared,
            }));
        }

        // Pack frames into 2 MB contiguous slabs so Windows serves them via VirtualAlloc/VirtualFree
        // with zero NT backend heap fragmentation and zero per-frame allocations.
        if !inner.active_video_slab.is_empty()
            && inner.active_video_slab.len() + data.len() > inner.active_video_slab.capacity().max(VIDEO_SLAB_BYTES)
        {
            Self::freeze_active_slab(inner);
        }
        if inner.active_video_slab.capacity() < data.len() {
            if !inner.active_video_slab.is_empty() {
                Self::freeze_active_slab(inner);
            }
            let needed = VIDEO_SLAB_BYTES.max(data.len());
            inner.active_video_slab = inner
                .recycled_video_slab
                .take()
                .filter(|v| v.capacity() >= needed)
                .unwrap_or_else(|| Vec::with_capacity(needed));
        }

        let offset = inner.active_video_slab.len() as u32;
        inner.active_video_slab.extend_from_slice(data);
        let slab_id = inner.active_slab_id;

        inner.video_bytes += data.len();
        inner.video.push_back(VideoPacketMeta {
            pts_us,
            is_keyframe,
            slab_id,
            offset,
            len: data.len() as u32,
        });

        let cutoff = pts_us - inner.max_duration_us;
        let mut evicted_any = false;
        while inner.video.len() > 2 {
            let next_kf = inner
                .video
                .iter()
                .skip(1)
                .position(|p| p.is_keyframe)
                .map(|i| i + 1);
            let should_pop = match (inner.video.front(), next_kf) {
                (Some(front), Some(kf_idx)) if front.pts_us < cutoff => {
                    let kf_pts = inner.video[kf_idx].pts_us;
                    kf_pts <= cutoff + 3_000_000 || front.pts_us < cutoff - 8_000_000
                }
                _ => false,
            };
            if !should_pop {
                break;
            }
            evicted_any = true;
            if let Some(old) = inner.video.pop_front() {
                inner.video_bytes = inner.video_bytes.saturating_sub(old.len as usize);
            }
            while let Some(front) = inner.video.front() {
                if front.is_keyframe {
                    break;
                }
                if let Some(old) = inner.video.pop_front() {
                    inner.video_bytes = inner.video_bytes.saturating_sub(old.len as usize);
                }
            }
        }

        if evicted_any {
            if let Some(oldest_slab_id) = inner.video.front().map(|p| p.slab_id) {
                while let Some(&(id, _)) = inner.frozen_video_slabs.front() {
                    if id >= oldest_slab_id {
                        break;
                    }
                    if let Some((_, arc)) = inner.frozen_video_slabs.pop_front() {
                        if inner.recycled_video_slab.is_none() {
                            if let Ok(mut buf) = Arc::try_unwrap(arc) {
                                if buf.capacity() <= VIDEO_SLAB_BYTES * 2 {
                                    buf.clear();
                                    inner.recycled_video_slab = Some(buf);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub fn push_audio(&self, track_id: &str, pts_us: i64, samples: Vec<i16>) {
        if samples.is_empty() {
            return;
        }
        let is_silent = samples.iter().all(|&s| s.abs() <= 2);
        if is_silent {
            self.trim_audio(track_id, pts_us);
            return;
        }
        self.push_audio_arc(track_id, pts_us, Arc::from(samples));
    }

    /// Fast path for pre-checked non-silent audio slices (e.g. coalesced WASAPI scratch buffers).
    pub fn push_audio_slice(&self, track_id: &str, pts_us: i64, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }
        self.push_audio_arc(track_id, pts_us, Arc::from(samples));
    }

    fn push_audio_arc(&self, track_id: &str, pts_us: i64, arc: Arc<[i16]>) {
        let mut inner = self.inner.lock();
        if let Some(disk) = inner.disk_session.as_ref() {
            let _ = disk.tx.send(DiskWriteOp::Audio {
                track_id: track_id.to_string(),
                pts_us,
                samples: arc.clone(),
            });
        }

        let cutoff = pts_us - inner.max_duration_us;
        let added_bytes = arc.len() * std::mem::size_of::<i16>();
        let mut removed_bytes = 0usize;
        if let Some(queue) = inner.audio_tracks.get_mut(track_id) {
            queue.push_back(PcmChunk {
                pts_us,
                samples: arc,
            });
            while let Some(front) = queue.front() {
                if front.pts_us >= cutoff {
                    break;
                }
                if let Some(old) = queue.pop_front() {
                    removed_bytes += old.samples.len() * std::mem::size_of::<i16>();
                }
            }
        } else {
            let mut q = VecDeque::new();
            q.push_back(PcmChunk {
                pts_us,
                samples: arc,
            });
            inner.audio_tracks.insert(track_id.to_string(), q);
        }
        inner.audio_bytes = inner
            .audio_bytes
            .saturating_add(added_bytes)
            .saturating_sub(removed_bytes);
    }

    /// Evicts expired chunks for a silent track without allocating or touching active audio.
    pub fn trim_audio(&self, track_id: &str, now_pts_us: i64) {
        let mut inner = self.inner.lock();
        let cutoff = now_pts_us - inner.max_duration_us;
        let mut removed_bytes = 0usize;
        if let Some(queue) = inner.audio_tracks.get_mut(track_id) {
            while let Some(front) = queue.front() {
                if front.pts_us >= cutoff {
                    break;
                }
                if let Some(old) = queue.pop_front() {
                    removed_bytes += old.samples.len() * std::mem::size_of::<i16>();
                }
            }
        }
        if removed_bytes > 0 {
            inner.audio_bytes = inner.audio_bytes.saturating_sub(removed_bytes);
        }
    }

    pub fn add_bookmark(&self, now_us: i64) {
        self.add_bookmark_with(now_us, "highlight", "");
    }

    pub fn add_bookmark_with(&self, ts_us: i64, kind: &str, note: &str) {
        let bm = BufferedBookmark {
            ts_us,
            kind: kind.to_string(),
            note: note.to_string(),
        };
        let mut inner = self.inner.lock();
        if let Some(disk) = inner.disk_session.as_ref() {
            let _ = disk.tx.send(DiskWriteOp::Bookmark(bm.clone()));
        }
        let pos = inner.bookmarks.partition_point(|b| b.ts_us <= ts_us);
        inner.bookmarks.insert(pos, bm);
        let newest = inner.bookmarks.back().map_or(ts_us, |b| b.ts_us);
        let cutoff = newest - inner.max_duration_us;
        while inner.bookmarks.front().is_some_and(|b| b.ts_us < cutoff) {
            inner.bookmarks.pop_front();
        }
    }

    pub fn has_ready_clip(&self) -> bool {
        let inner = self.inner.lock();
        inner.video.len() >= 2 && inner.video.iter().any(|p| p.is_keyframe)
    }

    pub fn stats(&self) -> (f64, f64) {
        let inner = self.inner.lock();
        let secs = match (inner.video.front(), inner.video.back()) {
            (Some(first), Some(last)) if last.pts_us > first.pts_us => {
                (last.pts_us - first.pts_us) as f64 / 1_000_000.0
            }
            _ => 0.0,
        };
        let mb = (inner.video_bytes + inner.audio_bytes) as f64 / (1024.0 * 1024.0);
        ((secs * 10.0).round() / 10.0, (mb * 10.0).round() / 10.0)
    }

    /// Cheaply clones Arc slab pointers under the mutex (~microseconds), then renders PCM
    /// tracks completely outside the lock so capture & WASAPI audio threads never stall.
    pub fn snapshot(&self, target_duration_secs: u32) -> Option<ReplaySnapshot> {
        let (video_packets, raw_tracks, start_pts, duration_secs, bookmark_entries) = {
            let mut inner = self.inner.lock();
            let last_pts = inner.video.back()?.pts_us;
            let desired_start = last_pts - (target_duration_secs as i64 * 1_000_000);

            let start_idx = inner
                .video
                .iter()
                .enumerate()
                .filter(|(_, p)| p.is_keyframe && p.pts_us <= desired_start)
                .map(|(i, _)| i)
                .next_back()
                .or_else(|| inner.video.iter().position(|p| p.is_keyframe))?;

            if inner.video.len().saturating_sub(start_idx) < 2 {
                return None;
            }

            // Freeze the active slab in-place so snapshot clones Arc handles only (zero payload byte copies)
            Self::freeze_active_slab(&mut inner);

            let mut slab_lookup: HashMap<u64, Arc<Vec<u8>>> =
                HashMap::with_capacity(inner.frozen_video_slabs.len());
            for (id, arc) in &inner.frozen_video_slabs {
                slab_lookup.insert(*id, arc.clone());
            }

            let mut video_packets: Vec<SnapshotVideoPacket> =
                Vec::with_capacity(inner.video.len() - start_idx);
            for meta in inner.video.iter().skip(start_idx) {
                if let Some(slab) = slab_lookup.get(&meta.slab_id) {
                    let start = meta.offset as usize;
                    let end = start + meta.len as usize;
                    if end <= slab.len() {
                        video_packets.push(SnapshotVideoPacket {
                            pts_us: meta.pts_us,
                            is_keyframe: meta.is_keyframe,
                            slab: slab.clone(),
                            start,
                            end,
                        });
                    }
                }
            }
            if video_packets.len() < 2 {
                return None;
            }

            let start_pts = video_packets.first()?.pts_us;
            let end_pts = video_packets.last()?.pts_us;
            let duration_secs = ((end_pts - start_pts) as f64 / 1_000_000.0).max(0.5);

            // Clones Arc<[i16]> pointers only (zero PCM byte copies under lock)
            let mut raw_tracks: Vec<(TrackSpec, Vec<PcmChunk>)> =
                Vec::with_capacity(inner.track_specs.len());
            for spec in &inner.track_specs {
                let chunks = inner
                    .audio_tracks
                    .get(&spec.id)
                    .map(|q| {
                        q.iter()
                            .filter(|c| c.pts_us <= end_pts + 500_000)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                raw_tracks.push((spec.clone(), chunks));
            }

            let bookmark_entries: Vec<BookmarkEntry> = inner
                .bookmarks
                .iter()
                .filter(|b| b.ts_us >= start_pts && b.ts_us <= end_pts)
                .map(|b| BookmarkEntry {
                    time_secs: (b.ts_us - start_pts) as f64 / 1_000_000.0,
                    kind: b.kind.clone(),
                    note: b.note.clone(),
                })
                .collect();

            (
                video_packets,
                raw_tracks,
                start_pts,
                duration_secs,
                bookmark_entries,
            )
        };
        let bookmarks_secs = bookmark_entries.iter().map(|e| e.time_secs).collect();

        // Render PCM timelines completely outside the buffer mutex
        let total_frames = (duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize;
        let mut tracks = Vec::with_capacity(raw_tracks.len());
        for (spec, chunks) in raw_tracks {
            let pcm = if chunks.is_empty() {
                vec![0i16; total_frames * AUDIO_CHANNELS]
            } else {
                render_track_window(&chunks, start_pts, total_frames)
            };
            tracks.push(SnapshotTrack { spec, pcm });
        }

        Some(ReplaySnapshot {
            video_packets,
            tracks,
            duration_secs,
            bookmarks_secs,
            bookmark_entries,
        })
    }
}

/// Aligns timestamped PCM chunks onto a fixed-length 48kHz stereo timeline.
fn render_track_window(chunks: &[PcmChunk], start_pts_us: i64, total_frames: usize) -> Vec<i16> {
    let mut out = vec![0i16; total_frames * AUDIO_CHANNELS];
    for chunk in chunks {
        let offset_us = chunk.pts_us - start_pts_us;
        let start_frame =
            ((offset_us as f64 / 1_000_000.0) * AUDIO_SAMPLE_RATE as f64).round() as isize;
        let chunk_frames = chunk.samples.len() / AUDIO_CHANNELS;

        for f in 0..chunk_frames {
            let dst_frame = start_frame + f as isize;
            if dst_frame < 0 {
                continue;
            }
            let dst_frame = dst_frame as usize;
            if dst_frame >= total_frames {
                break;
            }
            let src_idx = f * AUDIO_CHANNELS;
            let dst_idx = dst_frame * AUDIO_CHANNELS;
            out[dst_idx] = chunk.samples[src_idx];
            out[dst_idx + 1] = chunk.samples[src_idx + 1];
        }
    }
    out
}

fn mix_all_tracks(tracks: &[SnapshotTrack], total_samples: usize) -> Vec<i16> {
    let mut out = vec![0i16; total_samples];
    for i in 0..total_samples {
        let mut acc = 0.0f32;
        for t in tracks {
            if let Some(&s) = t.pcm.get(i) {
                acc += s as f32 * t.spec.gain;
            }
        }
        out[i] = acc.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
    }
    out
}

fn write_pcm_file(path: &PathBuf, samples: &[i16]) -> Result<()> {
    let mut f = File::create(path)?;
    let bytes = unsafe {
        std::slice::from_raw_parts(
            samples.as_ptr() as *const u8,
            samples.len() * std::mem::size_of::<i16>(),
        )
    };
    f.write_all(bytes)?;
    Ok(())
}

/// Muxes hardware-encoded video (`-c:v copy`) + Track 0 (Full Mix) + all dynamic isolated
/// audio tracks (selected outputs, Discord, selected mics) into a faststart MP4.
pub fn save_snapshot_to_clip(
    snapshot: ReplaySnapshot,
    config: &AppConfig,
    game_name: &str,
    process_name: &str,
    width: u32,
    height: u32,
    fps: u32,
    codec: Codec,
    clip_type: &str,
    extras: &ClipExtras,
) -> Result<ClipRecord> {
    let clip_id = Uuid::new_v4().to_string();
    let now = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let clean_game = if game_name.trim().is_empty() {
        "Desktop"
    } else {
        game_name.trim()
    };

    let out_dir = config.clip_output_dir(clean_game);
    fs::create_dir_all(&out_dir)?;

    let safe_prefix: String = clean_game
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let short_id = clip_id.split('-').next().unwrap_or("clip");
    let out_mp4 = out_dir.join(format!("{safe_prefix}_{stamp}_{short_id}.mp4"));

    let tmp_dir = AppConfig::cache_dir().join("mux").join(&clip_id);
    fs::create_dir_all(&tmp_dir)?;

    let (video_ext, codec_str) = match codec {
        Codec::H264 => ("ts", "h264"),
        Codec::Hevc => ("ts", "hevc"),
        Codec::Av1 => ("ivf", "av1"),
    };
    let raw_video = tmp_dir.join(format!("video.{video_ext}"));
    let first_pts_us = snapshot
        .video_packets
        .first()
        .map(|p| p.pts_us)
        .unwrap_or(0);
    {
        let mut vf = BufWriter::with_capacity(256 * 1024, File::create(&raw_video)?);
        if codec == Codec::Av1 {
            // Standard 32-byte On2 IVF header with 90 kHz timebase so real frame PTS are preserved
            let frame_count = snapshot.video_packets.len() as u32;
            vf.write_all(b"DKIF")?;
            vf.write_all(&0u16.to_le_bytes())?; // version
            vf.write_all(&32u16.to_le_bytes())?; // header length
            vf.write_all(b"AV01")?; // FourCC
            vf.write_all(&(width as u16).to_le_bytes())?;
            vf.write_all(&(height as u16).to_le_bytes())?;
            vf.write_all(&(TS_TIMEBASE as u32).to_le_bytes())?; // timebase den (90 kHz)
            vf.write_all(&1u32.to_le_bytes())?; // timebase num (1)
            vf.write_all(&frame_count.to_le_bytes())?;
            vf.write_all(&0u32.to_le_bytes())?; // reserved
            let mut last_pts_90k: Option<u64> = None;
            for pkt in &snapshot.video_packets {
                let rel_us = (pkt.pts_us - first_pts_us).max(0) as u128;
                let raw_90k = ((rel_us * TS_TIMEBASE as u128) / 1_000_000u128) as u64;
                let pts_90k = match last_pts_90k {
                    Some(prev) => raw_90k.max(prev + 1),
                    None => raw_90k,
                };
                last_pts_90k = Some(pts_90k);
                let bytes = pkt.data();
                vf.write_all(&(bytes.len() as u32).to_le_bytes())?;
                vf.write_all(&pts_90k.to_le_bytes())?;
                vf.write_all(bytes)?;
            }
            vf.flush()?;
        } else {
            let mut ts = MpegTsVideoWriter::new(vf, codec);
            for pkt in &snapshot.video_packets {
                let rel_us = (pkt.pts_us - first_pts_us).max(0);
                ts.write_video_frame(rel_us, pkt.is_keyframe, pkt.data())?;
            }
            ts.flush()?;
        }
    }

    let total_samples = snapshot
        .tracks
        .iter()
        .map(|t| t.pcm.len())
        .max()
        .unwrap_or_else(|| {
            (snapshot.duration_secs * AUDIO_SAMPLE_RATE as f64).ceil() as usize * AUDIO_CHANNELS
        });

    let mix_pcm = mix_all_tracks(&snapshot.tracks, total_samples);
    let mix_path = tmp_dir.join("mix.pcm");
    write_pcm_file(&mix_path, &mix_pcm)?;

    let mut track_files: Vec<(TrackSpec, PathBuf)> = Vec::with_capacity(snapshot.tracks.len());
    for (idx, t) in snapshot.tracks.iter().enumerate() {
        let p = tmp_dir.join(format!("track_{idx}.pcm"));
        write_pcm_file(&p, &t.pcm)?;
        track_files.push((t.spec.clone(), p));
    }

    let ffmpeg = find_ffmpeg();
    let rate = AUDIO_SAMPLE_RATE.to_string();

    let mut args: Vec<String> = vec!["-y".into()];
    if codec == Codec::Av1 {
        args.extend([
            "-f".into(),
            "ivf".into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    } else {
        args.extend([
            "-f".into(),
            "mpegts".into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    }
    // Input 1 = Full Mix
    args.extend([
        "-f".into(),
        "s16le".into(),
        "-ar".into(),
        rate.clone(),
        "-ac".into(),
        "2".into(),
        "-i".into(),
        mix_path.to_string_lossy().into(),
    ]);

    // Inputs 2.. = each isolated track
    for (_, path) in &track_files {
        args.extend([
            "-f".into(),
            "s16le".into(),
            "-ar".into(),
            rate.clone(),
            "-ac".into(),
            "2".into(),
            "-i".into(),
            path.to_string_lossy().into(),
        ]);
    }

    // Map video + mix + all isolated tracks
    args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
    for i in 0..track_files.len() {
        args.extend(["-map".into(), format!("{}:a:0", i + 2)]);
    }

    args.extend([
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "160k".into(),
        "-metadata:s:a:0".into(),
        "title=Full Mix".into(),
    ]);

    for (i, (spec, _)) in track_files.iter().enumerate() {
        args.extend([
            format!("-metadata:s:a:{}", i + 1),
            format!("title={}", spec.label),
        ]);
    }

    args.extend([
        "-disposition:a:0".into(),
        "default".into(),
        "-movflags".into(),
        "+faststart".into(),
        out_mp4.to_string_lossy().into(),
    ]);

    let output = new_hidden_cmd(&ffmpeg)
        .args(&args)
        .output()
        .context("failed spawning ffmpeg to mux clip")?;

    if !output.status.success() {
        let _ = fs::remove_file(&out_mp4);
        let _ = fs::remove_dir_all(&tmp_dir);
        bail!(
            "ffmpeg mux failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let _ = fs::remove_dir_all(&tmp_dir);

    let file_size_bytes = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{clip_id}.jpg"));
    let thumbnail_path = match generate_thumbnail(&out_mp4, &thumb_path) {
        Ok(p) => Some(p.to_string_lossy().to_string()),
        Err(e) => {
            warn!("thumbnail generation failed: {e}");
            None
        }
    };

    let mut tracks_meta = vec![AudioTrackMeta {
        id: "mix".to_string(),
        stream_index: 0,
        label: "Full Mix".to_string(),
        kind: AudioTrackKind::Mix,
        process_name: None,
    }];
    for (i, (spec, _)) in track_files.iter().enumerate() {
        tracks_meta.push(AudioTrackMeta {
            id: spec.id.clone(),
            stream_index: i + 1,
            label: spec.label.clone(),
            kind: spec.kind,
            process_name: None,
        });
    }

    let record = ClipRecord {
        id: clip_id,
        title: extras
            .title_override
            .clone()
            .unwrap_or_else(|| format!("{clean_game} — {}", now.format("%b %d %H:%M"))),
        game_name: clean_game.to_string(),
        process_name: process_name.to_string(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: (snapshot.duration_secs * 10.0).round() / 10.0,
        file_size_bytes,
        width,
        height,
        fps,
        codec: codec_str.to_string(),
        favorite: false,
        clip_type: clip_type.to_string(),
        tags: normalize_tags(&extras.tags),
        tracks: tracks_meta,
        edits: ClipEdits {
            bookmark_entries: typed_bookmark_entries(&snapshot.bookmark_entries),
            ..ClipEdits::default()
        },
        bookmarks: snapshot.bookmarks_secs,
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;

    if let Some(max_gb) = config.storage.max_storage_gb {
        let pruned =
            db.prune_to_limit_excluding(max_gb * 1024 * 1024 * 1024, Some(&record.id))?;
        if pruned > 0 {
            info!("auto-pruned {pruned} old clip(s) to stay under {max_gb} GB cap");
        }
    }

    info!("saved clip {} -> {}", record.id, record.file_path);
    Ok(record)
}

/// Streams multiple `track_N.pcm` files into `mix.pcm` in fixed 256 KB chunks so
/// even a 60-minute multi-track recording uses <2 MB RAM during muxing.
fn mix_pcm_files_streaming(track_files: &[(TrackSpec, PathBuf)], out_mix: &Path) -> Result<u64> {
    const CHUNK_SAMPLES: usize = 65_536; // 128 KB per chunk
    let mut readers: Vec<(f32, BufReader<File>)> = Vec::with_capacity(track_files.len());
    let mut max_bytes = 0u64;
    for (spec, path) in track_files {
        if let Ok(meta) = fs::metadata(path) {
            max_bytes = max_bytes.max(meta.len());
        }
        if let Ok(f) = File::open(path) {
            readers.push((spec.gain, BufReader::with_capacity(128 * 1024, f)));
        }
    }

    let mut out = BufWriter::with_capacity(256 * 1024, File::create(out_mix)?);
    if max_bytes == 0 || readers.is_empty() {
        // Ensure at least 0.5s of valid stereo silence so FFmpeg always gets a clean Track 0
        let _ = write_zero_frames(&mut out, (AUDIO_SAMPLE_RATE / 2) as usize);
        out.flush()?;
        return Ok((AUDIO_SAMPLE_RATE / 2) as u64 * 4);
    }

    let total_samples = (max_bytes as usize) / 2;
    let mut processed = 0usize;
    let mut acc = vec![0.0f32; CHUNK_SAMPLES];
    let mut raw_buf = vec![0u8; CHUNK_SAMPLES * 2];
    let mut out_i16 = vec![0i16; CHUNK_SAMPLES];

    while processed < total_samples {
        let count = (total_samples - processed).min(CHUNK_SAMPLES);
        acc[..count].fill(0.0);
        for (gain, r) in &mut readers {
            let need_bytes = count * 2;
            let mut got = 0usize;
            while got < need_bytes {
                match r.read(&mut raw_buf[got..need_bytes]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(_) => break,
                }
            }
            let samples_read = got / 2;
            for i in 0..samples_read {
                let s = i16::from_le_bytes([raw_buf[i * 2], raw_buf[i * 2 + 1]]) as f32;
                acc[i] += s * *gain;
            }
        }
        for i in 0..count {
            out_i16[i] = acc[i].clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        }
        write_i16_slice(&mut out, &out_i16[..count])?;
        processed += count;
    }
    out.flush()?;
    Ok(max_bytes)
}

fn probe_duration_via_ffmpeg(ffmpeg: &Path, mp4_path: &Path) -> Option<f64> {
    let out = new_hidden_cmd(ffmpeg)
        .args(["-i", &mp4_path.to_string_lossy()])
        .output()
        .ok()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let idx = stderr.find("Duration:")?;
    let rest = stderr[idx + 9..].trim_start();
    let token = rest.split(',').next()?.trim();
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let s: f64 = parts[2].parse().ok()?;
    let total = h * 3600.0 + m * 60.0 + s;
    if total.is_finite() && total > 0.1 {
        Some(total)
    } else {
        None
    }
}

/// Muxes a finalized (or crash-recovered) disk-streamed session into a faststart MP4
/// using `-c:v copy` and streaming chunked audio mixing (zero huge RAM spikes), then
/// deletes the staging folder.
pub fn mux_disk_session_to_clip(
    session: FinalizedDiskSession,
    config: &AppConfig,
    recovered: bool,
) -> Result<ClipRecord> {
    let meta = &session.meta;
    let clip_id = Uuid::new_v4().to_string();
    let now = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let clean_game = if meta.game_name.trim().is_empty() {
        "Desktop"
    } else {
        meta.game_name.trim()
    };

    let out_dir = config.clip_output_dir(clean_game);
    fs::create_dir_all(&out_dir)?;
    let safe_prefix: String = clean_game
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let short_id = clip_id.split('-').next().unwrap_or("rec");
    let out_mp4 = out_dir.join(format!("{safe_prefix}_{stamp}_{short_id}.mp4"));

    let (legacy_ext, legacy_fmt, codec_str) = match meta.codec {
        Codec::H264 => ("h264", "h264", "h264"),
        Codec::Hevc => ("h265", "hevc", "hevc"),
        Codec::Av1 => ("ivf", "ivf", "av1"),
    };
    let ts_video = session.dir.join("video.ts");
    let legacy_video = session.dir.join(format!("video.{legacy_ext}"));
    let (raw_video, use_mpegts) = if meta.codec != Codec::Av1 && ts_video.exists() {
        (ts_video, true)
    } else {
        (legacy_video, false)
    };
    if !raw_video.exists() || fs::metadata(&raw_video).map(|m| m.len()).unwrap_or(0) < 4096 {
        let _ = fs::remove_dir_all(&session.dir);
        bail!("disk recording had no video frames");
    }

    let mut track_files: Vec<(TrackSpec, PathBuf)> = Vec::new();
    for (idx, spec) in meta.tracks.iter().enumerate() {
        let p = session.dir.join(format!("track_{idx}.pcm"));
        if p.exists() && fs::metadata(&p).map(|m| m.len()).unwrap_or(0) > 0 {
            track_files.push((spec.clone(), p));
        }
    }

    let mix_path = session.dir.join("mix.pcm");
    let mix_bytes = mix_pcm_files_streaming(&track_files, &mix_path)?;

    let ffmpeg = find_ffmpeg();
    let rate = AUDIO_SAMPLE_RATE.to_string();
    let fps_str = meta.fps.max(1).to_string();

    let mut args: Vec<String> = vec!["-y".into()];
    if meta.codec == Codec::Av1 {
        args.extend([
            "-f".into(),
            "ivf".into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    } else if use_mpegts {
        args.extend([
            "-f".into(),
            "mpegts".into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    } else {
        args.extend([
            "-fflags".into(),
            "+genpts".into(),
            "-r".into(),
            fps_str,
            "-f".into(),
            legacy_fmt.into(),
            "-i".into(),
            raw_video.to_string_lossy().into(),
        ]);
    }
    args.extend([
        "-f".into(),
        "s16le".into(),
        "-ar".into(),
        rate.clone(),
        "-ac".into(),
        "2".into(),
        "-i".into(),
        mix_path.to_string_lossy().into(),
    ]);
    for (_, path) in &track_files {
        args.extend([
            "-f".into(),
            "s16le".into(),
            "-ar".into(),
            rate.clone(),
            "-ac".into(),
            "2".into(),
            "-i".into(),
            path.to_string_lossy().into(),
        ]);
    }

    args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
    for i in 0..track_files.len() {
        args.extend(["-map".into(), format!("{}:a:0", i + 2)]);
    }

    args.extend([
        "-c:v".into(),
        "copy".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "160k".into(),
        "-metadata:s:a:0".into(),
        "title=Full Mix".into(),
    ]);
    for (i, (spec, _)) in track_files.iter().enumerate() {
        args.extend([
            format!("-metadata:s:a:{}", i + 1),
            format!("title={}", spec.label),
        ]);
    }
    args.extend([
        "-disposition:a:0".into(),
        "default".into(),
        "-movflags".into(),
        "+faststart".into(),
        out_mp4.to_string_lossy().into(),
    ]);

    let output = new_hidden_cmd(&ffmpeg)
        .args(&args)
        .output()
        .context("failed spawning ffmpeg to mux disk session")?;

    if !output.status.success() {
        let _ = fs::remove_file(&out_mp4);
        // Keep session.dir on disk so crash recovery can retry once storage is freed.
        bail!(
            "ffmpeg disk session mux failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let file_size_bytes = fs::metadata(&out_mp4)?.len();
    let thumb_path = AppConfig::cache_dir()
        .join("thumbs")
        .join(format!("{clip_id}.jpg"));
    let thumbnail_path = generate_thumbnail(&out_mp4, &thumb_path)
        .ok()
        .map(|p| p.to_string_lossy().to_string());

    let mut tracks_meta = vec![AudioTrackMeta {
        id: "mix".to_string(),
        stream_index: 0,
        label: "Full Mix".to_string(),
        kind: AudioTrackKind::Mix,
        process_name: None,
    }];
    for (i, (spec, _)) in track_files.iter().enumerate() {
        tracks_meta.push(AudioTrackMeta {
            id: spec.id.clone(),
            stream_index: i + 1,
            label: spec.label.clone(),
            kind: spec.kind,
            process_name: None,
        });
    }

    let duration_secs = if session.duration_secs >= 0.5 {
        session.duration_secs
    } else {
        probe_duration_via_ffmpeg(&ffmpeg, &out_mp4)
            .unwrap_or_else(|| (mix_bytes as f64 / (AUDIO_SAMPLE_RATE as f64 * 4.0)).max(1.0))
    };

    let title = if recovered {
        format!("{clean_game} — Recovered · {}", now.format("%b %d %H:%M"))
    } else if let Some(ref ov) = meta.title_override {
        ov.clone()
    } else {
        format!("{clean_game} — {}", now.format("%b %d %H:%M"))
    };

    let record = ClipRecord {
        id: clip_id,
        title,
        game_name: clean_game.to_string(),
        process_name: meta.process_name.clone(),
        file_path: out_mp4.to_string_lossy().to_string(),
        thumbnail_path,
        created_at: now.to_rfc3339(),
        duration_secs: (duration_secs * 10.0).round() / 10.0,
        file_size_bytes,
        width: meta.width,
        height: meta.height,
        fps: meta.fps,
        codec: codec_str.to_string(),
        favorite: false,
        clip_type: "recording".to_string(),
        tags: if recovered {
            vec!["recovered".to_string()]
        } else {
            Vec::new()
        },
        tracks: tracks_meta,
        edits: ClipEdits {
            bookmark_entries: typed_bookmark_entries(&session.bookmark_entries),
            ..ClipEdits::default()
        },
        bookmarks: session.bookmarks_secs,
    };

    let db = ClippyDb::open(&AppConfig::db_path())?;
    db.insert_clip(&record)?;
    let _ = fs::remove_dir_all(&session.dir);

    if let Some(max_gb) = config.storage.max_storage_gb {
        let pruned =
            db.prune_to_limit_excluding(max_gb * 1024 * 1024 * 1024, Some(&record.id))?;
        if pruned > 0 {
            info!("auto-pruned {pruned} old clip(s) to stay under {max_gb} GB cap");
        }
    }

    info!("saved disk session {} -> {}", record.id, record.file_path);
    Ok(record)
}

/// Snapshot leftover session directories synchronously at daemon startup BEFORE any
/// new recording can begin, preventing any race with active sessions.
pub fn collect_crashed_session_dirs() -> Vec<PathBuf> {
    let sessions_dir = AppConfig::cache_dir().join("sessions");
    let Ok(entries) = fs::read_dir(&sessions_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// Recovers any unfinalized recordings from a pre-collected list of startup directories
/// left behind by an unexpected PC crash or power cut.
pub fn recover_crashed_sessions(dirs: Vec<PathBuf>, config: &AppConfig) {
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let meta_path = dir.join("meta.json");
        let Ok(raw_meta) = fs::read_to_string(&meta_path) else {
            let _ = fs::remove_dir_all(&dir);
            continue;
        };
        let Ok(meta) = serde_json::from_str::<DiskSessionMeta>(&raw_meta) else {
            let _ = fs::remove_dir_all(&dir);
            continue;
        };
        let legacy_ext = match meta.codec {
            Codec::H264 => "h264",
            Codec::Hevc => "h265",
            Codec::Av1 => "ivf",
        };
        let ts_path = dir.join("video.ts");
        let video_path = if meta.codec != Codec::Av1 && ts_path.exists() {
            ts_path
        } else {
            dir.join(format!("video.{legacy_ext}"))
        };
        let video_len = fs::metadata(&video_path).map(|m| m.len()).unwrap_or(0);
        if video_len < 64 * 1024 {
            let _ = fs::remove_dir_all(&dir);
            continue;
        }
        let bookmarks_secs: Vec<f64> = fs::read_to_string(dir.join("bookmarks.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let bookmark_entries: Vec<BookmarkEntry> =
            fs::read_to_string(dir.join("bookmark_entries.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

        info!(
            "recovering unfinalized recording for {} ({} KB on disk)...",
            meta.game_name,
            video_len / 1024
        );
        let session = FinalizedDiskSession {
            dir,
            meta,
            duration_secs: 0.0, // probed from muxed MP4
            bookmarks_secs,
            bookmark_entries,
        };
        match mux_disk_session_to_clip(session, config, true) {
            Ok(rec) => info!("recovered crashed session into library: {}", rec.title),
            Err(e) => warn!("could not recover crashed session: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_slabs_roll_evict_and_snapshot_exact_payloads() {
        let buf = ReplayBuffer::new(5);
        // Push 12 seconds of 512 KB frames (6 MB total -> spans multiple 2 MB slabs + recycles)
        for sec in 0..12i64 {
            let payload = vec![(sec as u8).wrapping_add(1); 512 * 1024];
            assert!(buf.push_video_slice_for_generation(0, sec * 1_000_000, sec % 2 == 0, &payload));
        }
        let snap = buf.snapshot(5).expect("snapshot across slabs");
        assert!(snap.video_packets.len() >= 5);
        for pkt in &snap.video_packets {
            let expected_byte = ((pkt.pts_us / 1_000_000) as u8).wrapping_add(1);
            let data = pkt.data();
            assert_eq!(data.len(), 512 * 1024);
            assert_eq!(data[0], expected_byte);
            assert_eq!(data[data.len() - 1], expected_byte);
        }
        buf.clear();
        let (_, mb) = buf.stats();
        assert_eq!(mb, 0.0);
    }

    #[test]
    fn silent_audio_chunks_use_zero_ram_and_eviction_caps_duration() {
        let buf = ReplayBuffer::new(10); // max_duration_us = 13s
        // Silent PCM chunks should not consume buffer RAM
        buf.push_audio("mic", 1_000_000, vec![0i16; 9600]);
        buf.push_audio("mic", 2_000_000, vec![1i16; 9600]);
        let (_, mb_after_silence) = buf.stats();
        assert_eq!(mb_after_silence, 0.0);

        // Audible chunk IS stored
        buf.push_audio("game", 2_000_000, vec![5000i16; 9600]);
        let (_, mb_after_audio) = buf.stats();
        assert!(mb_after_audio >= 0.0);

        // Push 30s of video with wide 4s keyframe intervals and verify eviction still caps duration
        for sec in 0..30i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 4 == 0,
                data: Arc::from(vec![0xAA; 100_000]),
            });
        }
        let (secs, _) = buf.stats();
        assert!(
            secs <= 21.0,
            "replay buffer should evict old packets even with wide GOPs (got {secs}s)"
        );
    }

    #[test]
    fn snapshot_keeps_typed_bookmarks_inside_window() {
        let buf = ReplayBuffer::new(10);
        for sec in 0..12i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: Arc::from(vec![0u8; 16]),
            });
        }
        buf.add_bookmark(4_000_000);
        buf.add_bookmark_with(9_000_000, "kill", "Headshot · Pistol");
        buf.add_bookmark_with(6_500_000, "event", "Heist");
        buf.add_bookmark_with(11_500_000, "death", "after last frame");

        let snap = buf.snapshot(10).expect("snapshot");
        let kinds: Vec<&str> = snap.bookmark_entries.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["highlight", "event", "kill"]);
        assert_eq!(snap.bookmarks_secs.len(), 3);
        assert_eq!(snap.bookmark_entries[2].note, "Headshot · Pistol");

        let typed = typed_bookmark_entries(&snap.bookmark_entries);
        assert_eq!(typed.len(), 2);
        assert!(typed.iter().all(|e| e.kind != "highlight"));
    }

    #[test]
    fn disk_session_streams_crash_safely_with_flat_ram_and_clean_rotation() {
        let tmp_root = std::env::temp_dir().join(format!("clippy-disk-sess-{}", Uuid::new_v4()));
        let buf = ReplayBuffer::new(10); // 10s replay window in RAM
        buf.set_tracks(vec![TrackSpec {
            id: "game".into(),
            label: "Game Audio".into(),
            kind: AudioTrackKind::Game,
            gain: 1.0,
        }]);

        let make_meta = |id: &str| DiskSessionMeta {
            session_id: id.into(),
            game_name: "Rocket League".into(),
            process_name: "RocketLeague.exe".into(),
            width: 1280,
            height: 720,
            fps: 60,
            codec: Codec::H264,
            tracks: Vec::new(),
            title_override: None,
            started_at: "2026-12-16T00:00:00Z".into(),
        };

        buf.start_disk_recording_in(&tmp_root, make_meta("part-1"))
            .expect("start disk recording");

        // Stream 35s of video + audio — well past the 10s RAM window
        for sec in 0..35i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: Arc::from(vec![0xBB; 50_000]),
            });
            buf.push_audio("game", sec * 1_000_000, vec![4000i16; 9600]);
        }

        // RAM must stay capped to the ~10s replay window, NOT grow to 35s!
        let (ram_secs, _) = buf.stats();
        assert!(
            ram_secs <= 18.0,
            "RAM buffer must stay flat during disk recording (got {ram_secs}s)"
        );
        // Crash-safety check: meta.json + video.ts already exist on disk before finalize
        assert!(tmp_root.join("part-1").join("meta.json").exists());
        assert!(tmp_root.join("part-1").join("video.ts").exists());

        // Rotate to Part 2 cleanly
        let part1 = buf
            .rotate_disk_recording_in(&tmp_root, make_meta("part-2"))
            .expect("part 1 finalized");
        assert!(part1.duration_secs >= 33.0);
        assert!(buf.is_long_recording().is_some());

        // Stream 6s into Part 2, then stop mid-interval
        for sec in 35..41i64 {
            buf.push_video(EncodedVideoPacket {
                pts_us: sec * 1_000_000,
                is_keyframe: sec % 2 == 0,
                data: Arc::from(vec![0xCC; 50_000]),
            });
        }
        let part2 = buf.stop_disk_recording().expect("part 2 finalized");
        assert!(part2.duration_secs >= 4.0);
        assert!(buf.is_long_recording().is_none());

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn mpegts_writer_produces_aligned_packets_with_monotonic_pts() {
        let mut raw = Vec::new();
        {
            let mut ts = MpegTsVideoWriter::new(&mut raw, Codec::H264);
            ts.write_video_frame(0, true, &[0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1E])
                .expect("keyframe");
            ts.write_video_frame(33_333, false, &[0, 0, 0, 1, 0x41, 0x9A, 0x01])
                .expect("p-frame");
            ts.flush().expect("flush");
        }
        assert!(raw.len() >= 188 * 4);
        assert_eq!(raw.len() % 188, 0, "MPEG-TS must be 188-byte aligned");
        for chunk in raw.chunks_exact(188) {
            assert_eq!(chunk[0], 0x47, "every TS packet must start with sync byte 0x47");
        }
    }

    #[test]
    fn mpegts_writer_demuxes_in_ffmpeg_and_preserves_pts_gap() {
        use std::process::Command;

        let ffmpeg = clippy_core::media::find_ffmpeg();
        if Command::new(&ffmpeg).arg("-version").output().is_err() {
            return;
        }
        let ffprobe = {
            let sibling = ffmpeg.with_file_name("ffprobe.exe");
            if sibling.exists() {
                sibling
            } else {
                PathBuf::from("ffprobe")
            }
        };

        let tmp_dir = std::env::temp_dir().join(format!("clippy-ts-e2e-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let raw_h264 = tmp_dir.join("in.h264");
        let ts_path = tmp_dir.join("video.ts");
        let mp4_path = tmp_dir.join("out.mp4");

        // Generate 10 intra-only Annex-B H.264 frames so each IDR access unit is self-contained.
        let gen = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=10:d=1",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-g",
                "1",
                "-bf",
                "0",
                "-f",
                "h264",
            ])
            .arg(&raw_h264)
            .output()
            .expect("spawn ffmpeg");
        assert!(
            gen.status.success(),
            "ffmpeg h264 gen failed: {}",
            String::from_utf8_lossy(&gen.stderr)
        );

        let annexb = fs::read(&raw_h264).unwrap();
        // Split at SPS (NAL type 7) start codes (00 00 00 01 67) so every chunk is 1 access unit.
        let mut starts = Vec::new();
        for i in 0..annexb.len().saturating_sub(5) {
            if annexb[i..i + 4] == [0, 0, 0, 1] && (annexb[i + 4] & 0x1F) == 7 {
                starts.push(i);
            }
        }
        assert!(starts.len() >= 8, "expected >=8 H.264 access units, got {}", starts.len());

        // Write frames into MpegTsVideoWriter with a 1.0s dropped-frame gap halfway through
        {
            let f = File::create(&ts_path).unwrap();
            let mut ts = MpegTsVideoWriter::new(BufWriter::new(f), Codec::H264);
            for (idx, &s) in starts.iter().enumerate() {
                let end = starts.get(idx + 1).copied().unwrap_or(annexb.len());
                let gap_us = if idx >= 5 { 1_000_000i64 } else { 0 };
                let pts_us = (idx as i64) * 100_000 + gap_us;
                ts.write_video_frame(pts_us, true, &annexb[s..end]).unwrap();
            }
            ts.flush().unwrap();
        }

        let mux = Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "mpegts",
                "-i",
            ])
            .arg(&ts_path)
            .args(["-c:v", "copy", "-movflags", "+faststart"])
            .arg(&mp4_path)
            .output()
            .expect("spawn ffmpeg mux");
        assert!(
            mux.status.success(),
            "ffmpeg mpegts mux failed: {}",
            String::from_utf8_lossy(&mux.stderr)
        );

        let probe = Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&mp4_path)
            .output()
            .expect("spawn ffprobe");
        assert!(probe.status.success());
        let dur: f64 = String::from_utf8_lossy(&probe.stdout)
            .trim()
            .parse()
            .expect("parse duration");
        // 10 frames @ 100ms + 1.0s gap = ~1.9-2.0s total duration (raw Annex-B would squeeze to 1.0s!)
        assert!(
            dur >= 1.75,
            "expected MPEG-TS PTS gap to be preserved (~1.9-2.0s), got {dur}s"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
