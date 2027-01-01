#[cfg(windows)]
pub mod win_hdr {
    use anyhow::{anyhow, bail, Result};
    use tracing::info;
    use windows::core::{Interface, PCSTR};
    use windows::Win32::Devices::Display::{
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
        DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
    };
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
    use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
        ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_FILTER_MIN_MAG_MIP_POINT,
        D3D11_SAMPLER_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
        D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_IMMUTABLE, D3D11_VIEWPORT,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{IDXGIFactory1, IDXGIOutput6};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFOEXW};

    #[derive(Debug, Clone, Copy)]
    pub struct HdrDisplayInfo {
        pub is_hdr: bool,
        pub sdr_white_nits: f32,
        pub max_luminance_nits: f32,
    }

    impl Default for HdrDisplayInfo {
        fn default() -> Self {
            Self {
                is_hdr: false,
                sdr_white_nits: 240.0,
                max_luminance_nits: 1000.0,
            }
        }
    }

    /// Queries the exact Windows 11 DXGI color space & user's SDR white-level slider
    /// for the given monitor using the provided DXGI factory.
    pub fn detect_monitor_hdr_with_factory(
        factory: &IDXGIFactory1,
        hmon: HMONITOR,
    ) -> HdrDisplayInfo {
        unsafe {
            let mut a_idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters(a_idx) {
                a_idx += 1;
                let mut o_idx = 0u32;
                while let Ok(output) = adapter.EnumOutputs(o_idx) {
                    o_idx += 1;
                    if let Ok(out6) = output.cast::<IDXGIOutput6>() {
                        if let Ok(desc1) = out6.GetDesc1() {
                            if desc1.Monitor == hmon {
                                let is_hdr = desc1.ColorSpace
                                    == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                                let max_lum = if desc1.MaxLuminance > 80.0 {
                                    desc1.MaxLuminance
                                } else {
                                    1000.0
                                };
                                let sdr_white = if is_hdr {
                                    query_sdr_white_nits(hmon).unwrap_or(240.0)
                                } else {
                                    80.0
                                };
                                return HdrDisplayInfo {
                                    is_hdr,
                                    sdr_white_nits: sdr_white,
                                    max_luminance_nits: max_lum,
                                };
                            }
                        }
                    }
                }
            }
            HdrDisplayInfo::default()
        }
    }

    /// Reads the exact Windows Settings -> Display -> HDR -> "SDR content brightness"
    /// white level in nits via `DisplayConfigGetDeviceInfo`.
    unsafe fn query_sdr_white_nits(hmon: HMONITOR) -> Option<f32> {
        let mut mon_info = MONITORINFOEXW::default();
        mon_info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut mon_info.monitorInfo as *mut _).as_bool() {
            return None;
        }
        let target_dev = &mon_info.szDevice;

        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            != ERROR_SUCCESS
        {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return None;
        }

        for path in &paths[..path_count as usize] {
            let mut src_name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut src_name.header) != 0 {
                continue;
            }
            let matched = src_name
                .viewGdiDeviceName
                .iter()
                .zip(target_dev.iter())
                .all(|(&a, &b)| a == b);
            if !matched {
                continue;
            }

            let mut sdr_info = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                    size: std::mem::size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                SDRWhiteLevel: 0,
            };
            if DisplayConfigGetDeviceInfo(&mut sdr_info.header) == 0 && sdr_info.SDRWhiteLevel > 0 {
                // Microsoft specification: nits = (SDRWhiteLevel / 1000.0) * 80.0
                let nits = (sdr_info.SDRWhiteLevel as f32 / 1000.0) * 80.0;
                return Some(nits.clamp(80.0, 600.0));
            }
        }
        None
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ToneMapParams {
        sdr_white_scale: f32,
        _pad: [f32; 3],
    }

    const HLSL_SOURCE: &str = r#"
Texture2D<float4> srcTex : register(t0);
SamplerState samp : register(s0);

cbuffer Params : register(b0) {
    float sdr_white_scale;
    float3 _pad;
};

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

VSOut vs_main(uint vid : SV_VertexID) {
    VSOut o;
    float2 uv = float2((vid << 1) & 2, vid & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float4 ps_main(VSOut i) : SV_Target {
    // WGC R16G16B16A16_FLOAT is scRGB linear Rec.709 where 1.0 = 80 nits.
    float3 rgb = max(srcTex.Sample(samp, i.uv).rgb, 0.0);
    rgb /= max(sdr_white_scale, 1.0);

    // C1-continuous MaxRGB shoulder roll-off:
    // Keeps SDR (0..0.80) exact 1:1 with zero dimming, smoothly compresses HDR highlights (>0.80) to 1.0.
    const float knee = 0.80;
    float max_c = max(rgb.r, max(rgb.g, rgb.b));
    if (max_c > knee) {
        float excess = max_c - knee;
        float headroom = 1.0 - knee;
        float mapped = knee + headroom * (excess / (excess + headroom));
        rgb *= (mapped / max_c);
    }

    rgb = saturate(rgb);

    // Exact IEC 61966-2-1 linear -> sRGB transfer curve
    float3 lo = rgb * 12.92;
    float3 hi = 1.055 * pow(rgb, 1.0 / 2.4) - 0.055;
    float3 srgb = lerp(hi, lo, step(rgb, 0.0031308));
    return float4(srgb, 1.0);
}
"#;

    /// Pure-GPU D3D11 HLSL scRGB (FP16 HDR) -> sRGB (BGRA8) tone-mapper.
    /// Zero CPU copies; feeds directly into D3D11 VideoProcessor (NV12) and screenshots.
    pub struct HdrToneMapper {
        vs: ID3D11VertexShader,
        ps: ID3D11PixelShader,
        sampler: ID3D11SamplerState,
        cbuffer: ID3D11Buffer,
        cached_src: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
        out_tex: Option<ID3D11Texture2D>,
        out_rtv: Option<ID3D11RenderTargetView>,
        tex_w: u32,
        tex_h: u32,
    }

    impl HdrToneMapper {
        pub fn new(device: &ID3D11Device, info: HdrDisplayInfo) -> Result<Self> {
            unsafe {
                let vs_blob = compile_shader("vs_main", "vs_5_0")?;
                let ps_blob = compile_shader("ps_main", "ps_5_0")?;

                let mut vs_opt = None;
                device.CreateVertexShader(
                    std::slice::from_raw_parts(
                        vs_blob.GetBufferPointer() as *const u8,
                        vs_blob.GetBufferSize(),
                    ),
                    None,
                    Some(&mut vs_opt),
                )?;
                let vs = vs_opt.ok_or_else(|| anyhow!("CreateVertexShader returned None"))?;

                let mut ps_opt = None;
                device.CreatePixelShader(
                    std::slice::from_raw_parts(
                        ps_blob.GetBufferPointer() as *const u8,
                        ps_blob.GetBufferSize(),
                    ),
                    None,
                    Some(&mut ps_opt),
                )?;
                let ps = ps_opt.ok_or_else(|| anyhow!("CreatePixelShader returned None"))?;

                let samp_desc = D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                };
                let mut samp_opt = None;
                device.CreateSamplerState(&samp_desc, Some(&mut samp_opt))?;
                let sampler = samp_opt.ok_or_else(|| anyhow!("CreateSamplerState returned None"))?;

                let sdr_white_scale = (info.sdr_white_nits / 80.0).clamp(1.0, 8.0);
                let init_params = ToneMapParams {
                    sdr_white_scale,
                    _pad: [0.0; 3],
                };
                let cb_desc = D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<ToneMapParams>() as u32,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: 0,
                    ..Default::default()
                };
                let init_data = D3D11_SUBRESOURCE_DATA {
                    pSysMem: &init_params as *const ToneMapParams as *const _,
                    SysMemPitch: 0,
                    SysMemSlicePitch: 0,
                };
                let mut cb_opt = None;
                device.CreateBuffer(&cb_desc, Some(&init_data), Some(&mut cb_opt))?;
                let cbuffer = cb_opt.ok_or_else(|| anyhow!("CreateBuffer returned None"))?;

                info!(
                    "HDR GPU tone-mapper ready (SDR white {:.0} nits, scale {:.2}x, display peak {:.0} nits)",
                    info.sdr_white_nits, sdr_white_scale, info.max_luminance_nits
                );

                Ok(Self {
                    vs,
                    ps,
                    sampler,
                    cbuffer,
                    cached_src: None,
                    out_tex: None,
                    out_rtv: None,
                    tex_w: 0,
                    tex_h: 0,
                })
            }
        }

        pub fn tone_map(
            &mut self,
            device: &ID3D11Device,
            context: &ID3D11DeviceContext,
            src_fp16: &ID3D11Texture2D,
            width: u32,
            height: u32,
        ) -> Result<&ID3D11Texture2D> {
            unsafe {
                if self.out_tex.is_none() || self.tex_w != width || self.tex_h != height {
                    let desc = D3D11_TEXTURE2D_DESC {
                        Width: width.max(2),
                        Height: height.max(2),
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0)
                            as u32,
                        CPUAccessFlags: 0,
                        MiscFlags: 0,
                    };
                    let mut tex_opt = None;
                    device.CreateTexture2D(&desc, None, Some(&mut tex_opt))?;
                    let tex = tex_opt.ok_or_else(|| anyhow!("HDR output texture None"))?;

                    let mut rtv_opt = None;
                    device.CreateRenderTargetView(&tex, None, Some(&mut rtv_opt))?;
                    let rtv = rtv_opt.ok_or_else(|| anyhow!("HDR output RTV None"))?;

                    self.out_tex = Some(tex);
                    self.out_rtv = Some(rtv);
                    self.tex_w = width;
                    self.tex_h = height;
                }

                let srv = match &self.cached_src {
                    Some((existing_tex, existing_srv))
                        if existing_tex.as_raw() == src_fp16.as_raw() =>
                    {
                        existing_srv.clone()
                    }
                    _ => {
                        let mut srv_opt: Option<ID3D11ShaderResourceView> = None;
                        device.CreateShaderResourceView(src_fp16, None, Some(&mut srv_opt))?;
                        let created = srv_opt.ok_or_else(|| anyhow!("HDR SRV None"))?;
                        self.cached_src = Some((src_fp16.clone(), created.clone()));
                        created
                    }
                };

                let vp = D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: width as f32,
                    Height: height as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                };
                context.RSSetViewports(Some(&[vp]));
                context.OMSetRenderTargets(Some(std::slice::from_ref(&self.out_rtv)), None);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                context.VSSetShader(&self.vs, None);
                context.PSSetShader(&self.ps, None);
                context.PSSetConstantBuffers(0, Some(&[Some(self.cbuffer.clone())]));
                context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
                context.PSSetShaderResources(0, Some(&[Some(srv)]));
                context.Draw(3, 0);

                // Unbind SRV & RTV so D3D11 VideoProcessor can read out_tex cleanly
                context.PSSetShaderResources(0, Some(&[None]));
                context.OMSetRenderTargets(None, None);

                self.out_tex
                    .as_ref()
                    .ok_or_else(|| anyhow!("HDR tone-mapped texture missing"))
            }
        }
    }

    unsafe fn compile_shader(entry: &str, target: &str) -> Result<ID3DBlob> {
        let mut entry_c = entry.as_bytes().to_vec();
        entry_c.push(0);
        let mut target_c = target.as_bytes().to_vec();
        target_c.push(0);

        let mut blob: Option<ID3DBlob> = None;
        let mut err_blob: Option<ID3DBlob> = None;
        let res = D3DCompile(
            HLSL_SOURCE.as_ptr() as *const _,
            HLSL_SOURCE.len(),
            None,
            None,
            None,
            PCSTR(entry_c.as_ptr()),
            PCSTR(target_c.as_ptr()),
            0,
            0,
            &mut blob,
            Some(&mut err_blob),
        );
        if let Err(e) = res {
            let msg = err_blob
                .map(|b| {
                    String::from_utf8_lossy(std::slice::from_raw_parts(
                        b.GetBufferPointer() as *const u8,
                        b.GetBufferSize(),
                    ))
                    .to_string()
                })
                .unwrap_or_else(|| e.to_string());
            bail!("HLSL compile failed ({entry}): {msg}");
        }
        blob.ok_or_else(|| anyhow!("D3DCompile returned None"))
    }
}
