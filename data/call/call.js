// SPDX-License-Identifier: GPL-3.0-only
// FluxCtrl's call page: joins the LiveKit room of a Fluxer voice channel or call with the grant
// FluxCtrl got from the Gateway, shows everyone (camera or initials, who's speaking), and sends the
// microphone (and camera when turned on). It talks to its window through window.fluxctrl (set by the
// window) and window.webkit.messageHandlers.flux.
'use strict';
window.addEventListener('error', (e) => { try { window.webkit.messageHandlers.flux.postMessage(JSON.stringify({ ev: 'error', msg: 'page: ' + e.message + ' @' + e.filename + ':' + e.lineno })); } catch (x) {} });
window.addEventListener('unhandledrejection', (e) => { try { window.webkit.messageHandlers.flux.postMessage(JSON.stringify({ ev: 'error', msg: 'page: ' + (e.reason && e.reason.message || e.reason) })); } catch (x) {} });
const LK = window.LivekitClient;
const T = {
  en: { connecting: 'Connecting…', connected: 'Connected', reconnecting: 'Reconnecting…', you: 'You', alone: 'Waiting for others to join', e2ee: 'This call encrypts its media; this phone may not be able to.', failed: 'Couldn’t connect: ' },
  nl: { connecting: 'Verbinden…', connected: 'Verbonden', reconnecting: 'Opnieuw verbinden…', you: 'Jij', alone: 'Wachten tot anderen meedoen', e2ee: 'Dit gesprek versleutelt de media; deze telefoon kan dat misschien niet.', failed: 'Kan niet verbinden: ' },
  fr: { connecting: 'Connexion…', connected: 'Connecté', reconnecting: 'Reconnexion…', you: 'Vous', alone: 'En attente des autres participants', e2ee: 'Cet appel chiffre ses médias ; ce téléphone ne le peut peut-être pas.', failed: 'Connexion impossible : ' },
  de: { connecting: 'Verbinden…', connected: 'Verbunden', reconnecting: 'Neu verbinden…', you: 'Du', alone: 'Warten, bis andere beitreten', e2ee: 'Dieser Anruf verschlüsselt seine Medien; dieses Telefon kann das vielleicht nicht.', failed: 'Verbindung fehlgeschlagen: ' },
};
let t = T.en;
const ICON = {
  mic: '<svg viewBox="0 0 16 16"><path d="M8 1a2.5 2.5 0 0 0-2.5 2.5v4a2.5 2.5 0 0 0 5 0v-4A2.5 2.5 0 0 0 8 1zM3.5 7h1.2a3.3 3.3 0 0 0 6.6 0h1.2a4.5 4.5 0 0 1-3.9 4.4V14h-1.2v-2.6A4.5 4.5 0 0 1 3.5 7z"/></svg>',
  micOff: '<svg viewBox="0 0 16 16"><path d="M2 1.3 14.7 14l-.9.9-3.2-3.2a4.5 4.5 0 0 1-2 .7V15H7.4v-2.6A4.5 4.5 0 0 1 3.5 8h1.2a3.3 3.3 0 0 0 4.9 2.9l-.9-.9a2.5 2.5 0 0 1-3.2-2.4V6.3L1.1 2.2zM8 1a2.5 2.5 0 0 1 2.5 2.5v3.6L5.6 2.3A2.5 2.5 0 0 1 8 1zm3.3 6h1.2c0 .7-.2 1.4-.5 2l-.9-.9c.1-.4.2-.7.2-1.1z"/></svg>',
  cam: '<svg viewBox="0 0 16 16"><path d="M2 4h8a1.5 1.5 0 0 1 1.5 1.5V7l3-2v6l-3-2v1.5A1.5 1.5 0 0 1 10 12H2A1.5 1.5 0 0 1 .5 10.5v-5A1.5 1.5 0 0 1 2 4z"/></svg>',
  camOff: '<svg viewBox="0 0 16 16"><path d="M1.3 1.3 14.7 14.7l-.9.9-3.2-3.2c-.2.1-.4.1-.6.1H2A1.5 1.5 0 0 1 .5 11V5.5c0-.6.4-1.2 1-1.4L.4 2.2zM4.2 4H10a1.5 1.5 0 0 1 1.5 1.5V7l3-2v6l-1.4-.9z"/></svg>',
  flip: '<svg viewBox="0 0 16 16"><path d="M8 2a6 6 0 0 1 5.6 3.8H15L12.8 9 10.5 5.8h1.6A4.5 4.5 0 0 0 3.6 6.5L2.3 5.8A6 6 0 0 1 8 2zM3.2 7l2.3 3.2H3.9a4.5 4.5 0 0 0 8.5.7l1.3.7A6 6 0 0 1 2.4 10.2H1z"/></svg>',
  speaker: '<svg viewBox="0 0 16 16"><path d="M7.3 1.6 3.8 4.5H1.5A1.5 1.5 0 0 0 0 6v4a1.5 1.5 0 0 0 1.5 1.5h2.3l3.5 2.9A.5.5 0 0 0 8 14V2a.5.5 0 0 0-.7-.4zM10.4 4.4a5 5 0 0 1 0 7.2l-1-1.1a3.5 3.5 0 0 0 0-5zm2.1-2.1a8 8 0 0 1 0 11.4l-1-1.1a6.5 6.5 0 0 0 0-9.2z"/></svg>',
  speakerOff: '<svg viewBox="0 0 16 16"><path d="M7.3 1.6 3.8 4.5H1.5A1.5 1.5 0 0 0 0 6v4a1.5 1.5 0 0 0 1.5 1.5h2.3l3.5 2.9A.5.5 0 0 0 8 14V2a.5.5 0 0 0-.7-.4zM10 5.6l1-1 2 2 2-2 1 1-2 2 2 2-1 1-2-2-2 2-1-1 2-2z"/></svg>',
  leave: '<svg viewBox="0 0 16 16"><path d="M8 5c3 0 5.6 1 7 2.6.3.4.3.9 0 1.2l-1.4 1.4a.8.8 0 0 1-1 .1l-1.8-1.1a.8.8 0 0 1-.4-.7V7.1A9 9 0 0 0 8 6.7a9 9 0 0 0-2.4.4v1.4c0 .3-.2.6-.4.7l-1.8 1.1a.8.8 0 0 1-1-.1L1 8.8a.9.9 0 0 1 0-1.2C2.4 6 5 5 8 5z"/></svg>',
};
const $ = (id) => document.getElementById(id);
let room = null;
let names = {};
let micOn = true, camOn = false, speakerOn = true, facing = 'user';

function post(obj) {
  try { window.webkit.messageHandlers.flux.postMessage(JSON.stringify(obj)); } catch (e) {}
}
function status(s) { $('status').textContent = s; }
function userOf(identity) {
  const m = /^user_(\d+)_/.exec(identity || '');
  return m ? m[1] : identity;
}
function nameOf(p) {
  if (p === room.localParticipant) return t.you;
  return names[userOf(p.identity)] || p.name || userOf(p.identity);
}
function initials(n) {
  return (n || '?').split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join('').toUpperCase();
}
function setButtons() {
  $('mic').innerHTML = micOn ? ICON.mic : ICON.micOff; $('mic').classList.toggle('off', !micOn);
  $('cam').innerHTML = camOn ? ICON.cam : ICON.camOff; $('cam').classList.toggle('off', !camOn);
  $('speaker').innerHTML = speakerOn ? ICON.speaker : ICON.speakerOff; $('speaker').classList.toggle('off', !speakerOn);
  $('flip').innerHTML = ICON.flip; $('flip').hidden = !camOn;
  $('leave').innerHTML = ICON.leave;
}
function render() {
  if (!room) return;
  const grid = $('grid');
  const people = [room.localParticipant, ...room.remoteParticipants.values()];
  grid.className = people.length <= 2 ? 'one' : '';
  const keep = new Set(people.map((p) => p.identity));
  for (const el of [...grid.children]) if (!keep.has(el.dataset.id)) el.remove();
  for (const p of people) {
    let tile = grid.querySelector(`[data-id="${CSS.escape(p.identity)}"]`);
    if (!tile) {
      tile = document.createElement('div');
      tile.className = 'tile' + (p === room.localParticipant ? ' local' : '');
      tile.dataset.id = p.identity;
      tile.innerHTML = '<div class="avatar"></div><div class="name"></div>';
      grid.appendChild(tile);
    }
    const n = nameOf(p);
    tile.querySelector('.avatar').textContent = initials(n);
    tile.querySelector('.name').textContent = n;
    tile.classList.toggle('speaking', p.isSpeaking);
    const pub = p.getTrackPublication(LK.Track.Source.Camera);
    let video = tile.querySelector('video');
    if (pub && pub.track && !pub.isMuted) {
      if (!video) { video = document.createElement('video'); video.autoplay = true; video.playsInline = true; video.muted = true; tile.prepend(video); }
      pub.track.attach(video);
    } else if (video) {
      video.remove();
    }
    let mm = tile.querySelector('.muted-mark');
    const mutedMic = !p.isMicrophoneEnabled;
    if (mutedMic && !mm) { mm = document.createElement('div'); mm.className = 'muted-mark'; mm.innerHTML = ICON.micOff.replace('<svg', '<svg width="14" height="14" fill="#fff"'); tile.appendChild(mm); }
    if (!mutedMic && mm) mm.remove();
  }
  status(people.length === 1 ? t.alone : `${t.connected} · ${people.length}`);
}

async function join(g) {
  t = T[g.lang] || T.en;
  if (g.theme === 'light') document.body.classList.add('light');
  names = g.names || {};
  $('title').textContent = g.title || '';
  status(t.connecting);
  setButtons();
  if (room) { try { await room.disconnect(); } catch (e) {} }
  const opts = { adaptiveStream: true, dynacast: true, audioCaptureDefaults: { echoCancellation: true, noiseSuppression: true, autoGainControl: true } };
  let keyProvider = null;
  if (g.e2ee_key) {
    try {
      keyProvider = new LK.ExternalE2EEKeyProvider();
      opts.e2ee = { keyProvider, worker: new Worker('livekit-client.e2ee.worker.js') };
    } catch (e) {
      keyProvider = null;
      $('notice').textContent = t.e2ee; $('notice').hidden = false;
    }
  }
  room = new LK.Room(opts);
  room.on(LK.RoomEvent.ParticipantConnected, render)
    .on(LK.RoomEvent.ParticipantDisconnected, render)
    .on(LK.RoomEvent.TrackSubscribed, (track) => {
      if (track.kind === 'audio') { const el = track.attach(); el.muted = !speakerOn; $('audio').appendChild(el); }
      render();
    })
    .on(LK.RoomEvent.TrackUnsubscribed, (track) => { track.detach().forEach((el) => el.remove()); render(); })
    .on(LK.RoomEvent.TrackMuted, render)
    .on(LK.RoomEvent.TrackUnmuted, render)
    .on(LK.RoomEvent.LocalTrackPublished, render)
    .on(LK.RoomEvent.LocalTrackUnpublished, render)
    .on(LK.RoomEvent.ActiveSpeakersChanged, render)
    .on(LK.RoomEvent.Reconnecting, () => status(t.reconnecting))
    .on(LK.RoomEvent.Reconnected, render)
    .on(LK.RoomEvent.Disconnected, () => { post({ ev: 'left' }); });
  try {
    if (keyProvider) { await keyProvider.setKey(g.e2ee_key); }
    await room.connect(g.endpoint, g.token);
    if (keyProvider) { try { await room.setE2EEEnabled(true); } catch (e) { $('notice').textContent = t.e2ee; $('notice').hidden = false; } }
    await room.localParticipant.setMicrophoneEnabled(micOn);
    render();
    post({ ev: 'connected' });
  } catch (e) {
    status(t.failed + (e && e.message ? e.message : e));
    post({ ev: 'error', msg: String(e && e.message ? e.message : e) });
  }
}

$('mic').onclick = async () => {
  micOn = !micOn; setButtons();
  if (room) await room.localParticipant.setMicrophoneEnabled(micOn);
  post({ ev: 'mute', on: !micOn }); render();
};
$('cam').onclick = async () => {
  camOn = !camOn; setButtons();
  try { if (room) await room.localParticipant.setCameraEnabled(camOn, { facingMode: facing }); } catch (e) { camOn = false; setButtons(); post({ ev: 'error', msg: String(e.message || e) }); }
  post({ ev: 'video', on: camOn }); render();
};
$('flip').onclick = async () => {
  facing = facing === 'user' ? 'environment' : 'user';
  const pub = room && room.localParticipant.getTrackPublication(LK.Track.Source.Camera);
  if (pub && pub.track) { try { await pub.track.restartTrack({ facingMode: facing }); } catch (e) {} }
};
$('speaker').onclick = () => {
  speakerOn = !speakerOn; setButtons();
  for (const el of $('audio').querySelectorAll('audio')) el.muted = !speakerOn;
};
$('leave').onclick = async () => {
  try { if (room) await room.disconnect(); } catch (e) {}
  post({ ev: 'left' });
};
window.fluxctrl = {
  grant: (json) => join(JSON.parse(json)),
  quit: async () => { try { if (room) await room.disconnect(); } catch (e) {} },
};
setButtons();
post({ ev: 'ready' });
