// Lua can't make HTTP requests from the client, so this page forwards events to the Clippy desktop app on the
// same PC. It also draws the /clippy menu and stays hidden the rest of the time.

const ENDPOINT = 'http://127.0.0.1:47821/events/game';
const REPO_URL = 'https://github.com/Gravxd/clippy';
const REQUEST_TIMEOUT_MS = 1500;
const PROBE_INTERVAL_MS = 5000;
const MIN_PAUSE_MS = 15_000;
const MAX_PAUSE_MS = 120_000;
const TEST_COOLDOWN_MS = 3000;
const LOG_LIMIT = 50;
const SEARCH_THRESHOLD = 8;

// 0 leaves the length to Clippy.
const CLIP_LENGTHS = [
  { value: 15, label: '15s' },
  { value: 30, label: '30s' },
  { value: 60, label: '60s' },
  { value: 0, label: 'Full' },
];

const RESOURCE = window.GetParentResourceName ? window.GetParentResourceName() : 'clippy_fivem';

const LINKS = {
  checking: { label: 'Checking', tone: 'idle', hint: 'Looking for Clippy on this PC.' },
  connected: { label: 'Connected', tone: 'good', hint: 'Clippy is running. A test event saves a clip.' },
  offline: { label: 'Clippy not running', tone: 'bad', hint: 'Start Clippy on this PC and it will connect by itself.' },
  disabled: { label: 'Game Events disabled in Clippy', tone: 'warn', hint: 'Clippy is running, but Game Events is off.' },
  blocked: { label: 'Server blocked in Clippy', tone: 'warn', hint: 'Your server list in Clippy blocks this server.' },
};

const OUTCOMES = {
  clipped: { label: 'Clipped', tone: 'good' },
  bookmarked: { label: 'Bookmarked', tone: 'good' },
  ignored: { label: 'Not saved', tone: 'idle', hint: 'Clippy isn’t recording, or this event is set to Off in it.' },
  limited: { label: 'Rate-limited', tone: 'warn' },
  noGame: { label: 'FiveM not detected', tone: 'warn' },
  rejected: { label: 'Rejected', tone: 'bad' },
  offline: { label: 'Offline', tone: 'bad' },
  disabled: { label: 'Disabled', tone: 'warn' },
  blocked: { label: 'Server blocked', tone: 'warn' },
};

const $ = (id) => document.getElementById(id);

let state = null;
let link = 'checking';
// What the player's Clippy supports, learned from the probe. Older versions don't say.
let app = {};
// Bucket shown in the menu, or null for the general settings.
let lobby = null;
let pausedUntil = 0;
let pauseMs = MIN_PAUSE_MS;
let probeTimer = 0;
const log = [];

async function nui(name, body = {}) {
  try {
    const res = await fetch(`https://${RESOURCE}/${name}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
    return await res.json();
  } catch {
    return null;
  }
}

/* Clippy connection */

async function post(body) {
  // AbortSignal.timeout is newer than some FiveM CEF builds.
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);

  try {
    const res = await fetch(ENDPOINT, {
      method: 'POST',
      headers: { 'Content-Type': 'text/plain' },
      body: JSON.stringify(body),
      signal: controller.signal,
    });
    const data = await res.json().catch(() => null);
    return { status: res.status, data };
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

function pause() {
  pausedUntil = Date.now() + pauseMs;
  pauseMs = Math.min(pauseMs * 2, MAX_PAUSE_MS);
}

function resume() {
  pausedUntil = 0;
  pauseMs = MIN_PAUSE_MS;
}

function setLink(next) {
  link = next;
  renderLink();
  renderAppLimits();
}

// An empty event is refused before it counts towards any limit: 403 when Game Events is off, 400 when it is on.
async function probe() {
  const res = await post({});

  if (!res) return setLink('offline');
  if (res.status === 403) return setLink('disabled');

  // Only a real event can tell whether the server is still blocked.
  if (link === 'blocked') return;

  const { actions, full_session, replay_secs } = res.data ?? {};
  const changed = app.fullSession !== full_session || app.replaySecs !== replay_secs;
  app = { known: true, actions, fullSession: full_session, replaySecs: replay_secs };

  resume();
  setLink('connected');

  if (state && changed) {
    renderGeneral();
    renderEvents();
  }
}

async function deliver(payload) {
  const res = await post(payload);

  if (!res) {
    pause();
    setLink('offline');
    return 'offline';
  }

  // Clippy answers the same way for "turned off" and "server blocked"; the probe tells them apart.
  if (res.status === 403) {
    pause();
    link = 'blocked';
    await probe();
    renderLink();
    return link;
  }

  resume();
  setLink('connected');

  if (res.status === 202) return { clip: 'clipped', bookmark: 'bookmarked' }[res.data?.action] ?? 'ignored';
  if (res.status === 409) return 'noGame';
  if (res.status === 429) return 'limited';
  return 'rejected';
}

async function handleEvent({ payload, notify, test }) {
  const outcome = !test && Date.now() < pausedUntil ? link : await deliver(payload);

  log.unshift({ time: new Date(), payload, outcome });
  log.length = Math.min(log.length, LOG_LIMIT);
  if (state) renderLog();

  if (notify && (outcome === 'clipped' || outcome === 'bookmarked')) {
    nui('notify', { label: payload.label, outcome: OUTCOMES[outcome].label });
  }
}

/* Rendering */

// Labels and notes come from other resources, so text is only ever set through textContent.
function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function textBlock(label, hint) {
  const text = el('div', 'text');
  text.append(el('div', 'label', label));
  if (hint) text.append(el('div', 'hint', hint));
  return text;
}

function toggleRow({ label, hint, checked, disabled = false, onChange }) {
  const row = el('div', 'row');
  const toggle = el('button', 'toggle');
  toggle.type = 'button';
  toggle.disabled = disabled;
  toggle.setAttribute('role', 'switch');
  toggle.setAttribute('aria-label', label);
  toggle.setAttribute('aria-checked', String(checked));

  toggle.addEventListener('click', async () => {
    const next = toggle.getAttribute('aria-checked') !== 'true';
    toggle.setAttribute('aria-checked', String(next));
    if (!(await onChange(next))) toggle.setAttribute('aria-checked', String(!next));
  });

  row.append(textBlock(label, hint), toggle);
  return row;
}

function segmented(name, options, selected, onSelect) {
  const group = el('div', 'segmented');
  group.setAttribute('role', 'group');
  group.setAttribute('aria-label', name);

  group.append(
    ...options.map(({ value, label, disabled = false, title }) => {
      const button = el('button', '', label);
      button.type = 'button';
      button.disabled = disabled;
      if (title) button.title = title;
      button.dataset.focus = `${name}:${value}`;
      button.setAttribute('aria-pressed', String(value === selected));
      button.addEventListener('click', () => onSelect(value));
      return button;
    }),
  );

  return group;
}

// The rows are rebuilt after a change, so the focused button has to be found again.
function keepFocus(draw) {
  const key = document.activeElement?.dataset.focus;
  draw();
  if (key) document.querySelector(`[data-focus="${CSS.escape(key)}"]`)?.focus();
}

// Lua answers with the new state, or false when it refused the change.
async function save(change) {
  const next = await nui('update', change);
  if (next && state) state = next;
  return Boolean(next);
}

function renderLink() {
  const { label, tone, hint } = LINKS[link];
  for (const node of document.querySelectorAll('[data-status-label]')) node.textContent = label;
  for (const node of document.querySelectorAll('[data-status-dot]')) node.dataset.tone = tone;
  $('status-hint').textContent = hint;
  $('download').classList.toggle('is-prominent', link === 'offline');
}

function renderAppLimits() {
  let notice = '';

  if (link === 'disabled') {
    notice = 'Game Events is off in Clippy, so nothing is saved. Turn it on in Clippy to use the settings below.';
  }

  $('app-notice').textContent = notice;
  $('app-notice').hidden = !notice;
  $('event-lists').classList.toggle('is-off', !state?.enabled || link === 'disabled');
}

function renderGeneral() {
  const rows = [
    toggleRow({
      label: 'Send events to Clippy',
      hint: app.fullSession
        ? 'Full Session Recording is on — enabled events drop bookmarks in your recording.'
        : 'Enabled events save a clip automatically.',
      checked: state.enabled,
      onChange: async (value) => {
        const saved = await save({ section: 'enabled', value });
        renderAppLimits();
        return saved;
      },
    }),
  ];
  if (!app.fullSession) {
    rows.push(clipLengthRow());
  }
  rows.push(
    toggleRow({
      label: 'In-game confirmation',
      hint: 'Show a notification when Clippy saves an event.',
      checked: state.notify,
      onChange: (value) => save({ section: 'notify', value }),
    }),
  );
  $('general').replaceChildren(...rows);
}

function clipLengthRow() {
  const row = el('div', 'row');
  const lengths = CLIP_LENGTHS.map((length) => ({ ...length, disabled: length.value > app.replaySecs }));

  row.append(
    textBlock('Clip length', 'Full is the replay length set in Clippy. Quality always follows Clippy.'),
    segmented('Clip length', lengths, state.clipSecs, async (value) => {
      if (await save({ section: 'clipSecs', value })) keepFocus(renderGeneral);
    }),
  );
  return row;
}

function renderLobbies() {
  $('lobbies').hidden = state.buckets.length === 0;
  if (!state.buckets.some(({ id }) => id === lobby)) lobby = null;

  $('lobby-list').replaceChildren(
    ...[{ id: null, label: 'Everywhere' }, ...state.buckets].map(({ id, label }) => {
      const chip = el('button', 'chip', label);
      chip.type = 'button';
      chip.dataset.focus = `lobby:${id}`;
      chip.setAttribute('aria-pressed', String(id === lobby));
      chip.addEventListener('click', () => {
        lobby = id;
        keepFocus(() => {
          renderLobbies();
          renderEvents();
        });
      });
      return chip;
    }),
  );

  const current = state.buckets.find(({ id }) => id === state.currentBucket);
  $('lobby-hint').textContent = [
    lobby === null ? 'Used in every lobby you haven’t changed.' : 'Only for this lobby. The rest follows Everywhere.',
    current && `You are in ${current.label} now.`,
  ].filter(Boolean).join(' ');
}

function eventRow(event) {
  const { action, own = false } = lobby === null ? event : event.buckets[lobby];
  const isOn = action !== 'off';
  const row = el('div', 'row');
  const controls = el('div', 'controls');

  const choose = async (value) => {
    if (await save({ section: 'actions', key: event.name, bucket: lobby, value })) keepFocus(renderEvents);
  };

  if (own) {
    const reset = el('button', 'text-button', 'Reset');
    reset.type = 'button';
    reset.setAttribute('aria-label', `Reset ${event.label}`);
    reset.addEventListener('click', () => choose(null));
    controls.append(reset);
  }

  const toggle = el('button', 'toggle');
  toggle.type = 'button';
  toggle.dataset.focus = `${event.name}:toggle`;
  toggle.setAttribute('role', 'switch');
  toggle.setAttribute('aria-label', event.label);
  toggle.setAttribute('aria-checked', String(isOn));
  toggle.addEventListener('click', () => choose(isOn ? 'off' : 'clip'));
  controls.append(toggle);

  const offHere = !own && !isOn && event.action !== 'off';
  const baseHint = event.description ?? event.name;
  const hint = offHere ? `${baseHint} · Off in this lobby by default` : baseHint;
  row.append(textBlock(event.label, hint), controls);
  return row;
}

function renderEvents() {
  const search = $('search');
  search.hidden = state.events.length <= SEARCH_THRESHOLD;
  if (search.hidden) search.value = '';

  const query = search.value.trim().toLowerCase();
  const matches = state.events.filter((event) =>
    [event.label, event.name, event.description].some((text) => text?.toLowerCase().includes(query)),
  );

  for (const [id, builtin] of [['builtin-events', true], ['custom-events', false]]) {
    const events = matches.filter((event) => event.builtin === builtin);
    const list = $(id);
    list.replaceChildren(
      ...events.map(eventRow),
    );
    list.hidden = events.length === 0;
    list.previousElementSibling.hidden = events.length === 0;
  }

  $('no-results').hidden = matches.length > 0;
}

function renderPrivacy() {
  $('privacy').replaceChildren(
    ...state.privacy.map((option) =>
      toggleRow({
        label: option.label,
        hint: option.allowed ? option.description : 'Not allowed on this server',
        checked: option.enabled,
        disabled: !option.allowed,
        onChange: (value) => save({ section: 'privacy', key: option.key, value }),
      }),
    ),
  );
}

function renderLog() {
  $('log').replaceChildren(
    ...log.map(({ time, payload, outcome }) => {
      const { label, tone, hint } = OUTCOMES[outcome] ?? OUTCOMES.offline;
      const context = payload.context ?? {};
      const player = context.other_id && `ID ${context.other_id}`;
      const details = [context.weapon, player, context.zone, payload.note].filter(Boolean).join(' · ');

      const row = el('div', 'row log-row');
      const result = el('div', 'outcome');
      const dot = el('span', 'dot');
      dot.dataset.tone = tone;
      result.append(dot, el('span', '', label));

      row.append(
        el('span', 'time', time.toLocaleTimeString('en-GB')),
        textBlock(payload.label, hint ?? details),
        result,
      );
      return row;
    }),
  );
  $('log').hidden = log.length === 0;
  $('log-empty').hidden = log.length > 0;
}

function render() {
  $('server').textContent = state.server;
  $('server-disabled').hidden = state.serverEnabled;
  $('test').disabled = !state.serverEnabled;
  renderLink();
  renderAppLimits();
  renderGeneral();
  renderLobbies();
  renderEvents();
  renderPrivacy();
  renderLog();
}

/* Menu */

const tabs = [...document.querySelectorAll('[role="tab"]')];

function selectTab(selected) {
  for (const tab of tabs) {
    const active = tab === selected;
    tab.setAttribute('aria-selected', String(active));
    tab.tabIndex = active ? 0 : -1;
    $(tab.getAttribute('aria-controls')).hidden = !active;
  }
  document.querySelector('.body').scrollTop = 0;
}

function open(next) {
  state = next;
  render();
  $('panel').hidden = false;
  $('panel').focus();

  clearInterval(probeTimer);
  probeTimer = setInterval(probe, PROBE_INTERVAL_MS);
  probe();
}

function hide() {
  clearInterval(probeTimer);
  $('panel').hidden = true;
  $('search').value = '';
  lobby = null;
  state = null;
}

function close() {
  hide();
  nui('close');
}

window.addEventListener('message', ({ data }) => {
  switch (data?.action) {
    case 'event':
      handleEvent(data);
      break;
    case 'open':
      open(data.state);
      break;
    case 'state':
      if (state) {
        state = data.state;
        render();
      }
      break;
    case 'close':
      hide();
      break;
  }
});

// On keyup, because closing on keydown hands the held Escape key to the game and opens the pause menu.
window.addEventListener('keyup', ({ key }) => {
  if (key === 'Escape' && state) close();
});

for (const [index, tab] of tabs.entries()) {
  tab.addEventListener('click', () => selectTab(tab));
  tab.addEventListener('keydown', ({ key }) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[key];
    if (!step) return;
    const next = tabs[(index + step + tabs.length) % tabs.length];
    selectTab(next);
    next.focus();
  });
}

$('close').addEventListener('click', close);
$('download').addEventListener('click', () => {
  if (typeof window.invokeNative === 'function') {
    window.invokeNative('openUrl', REPO_URL);
  } else {
    window.open(REPO_URL, '_blank', 'noopener,noreferrer');
  }
});
$('search').addEventListener('input', renderEvents);

$('test').addEventListener('click', () => {
  const button = $('test');
  button.disabled = true;
  setTimeout(() => {
    button.disabled = !(state?.serverEnabled ?? true);
  }, TEST_COOLDOWN_MS);
  nui('test');
});

selectTab(tabs[0]);

// The page can load before the client script has registered its callbacks.
(async () => {
  while (!(await nui('ready'))) await new Promise((resolve) => setTimeout(resolve, 1000));
})();
