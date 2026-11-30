(function() {
    console.debug('[Media] Installing native shim...');

    // Fullscreen & Picture-in-Picture state tracking
    window._isFullscreen = false;
    window._isPictureInPicture = false;

    document.addEventListener('fullscreenchange', () => {
        const fullscreen = !!document.fullscreenElement;
        if (window._isFullscreen === fullscreen) return;
        window._isFullscreen = fullscreen;
        console.log('[Media] Fullscreen changed:', fullscreen);
        // Notify player so UI updates (jellyfin-web listens for this)
        const player = window._mpvVideoPlayerInstance;
        if (player && player.events) {
            player.events.trigger(player, 'fullscreenchange');
        }
    });

    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && window._isFullscreen) {
            window.jmpNative.toggleFullscreen();
        }
    });

    // Double-click on video area toggles fullscreen.
    // Detected in JS because Wayland doesn't provide click count natively.
    (function() {
        let lastTime = 0, lastX = 0, lastY = 0;
        document.addEventListener('mousedown', (e) => {
            // left button only and only if clicked on main content (not header,
            // or controls)
            if (e.button !== 0 || !e.target.classList.contains("mainAnimatedPage")) return;
            const now = Date.now();
            const dx = e.clientX - lastX;
            const dy = e.clientY - lastY;
            if ((now - lastTime) < 500 && (dx * dx + dy * dy) < 25) {
                if (document.querySelector('.videoPlayerContainer')) {
                    if (window.jmpNative) window.jmpNative.toggleFullscreen();
                }
                lastTime = 0;
            } else {
                lastTime = now;
                lastX = e.clientX;
                lastY = e.clientY;
            }
        }, true);  // capture phase — before jellyfin-web can stopPropagation
    })();

    // Buffered ranges storage (updated by native code)
    window._bufferedRanges = [];
    window._nativeUpdateBufferedRanges = function(ranges) {
        window._bufferedRanges = ranges || [];
    };

    // Signal emulation (Qt-style connect/disconnect)
    function createSignal(name) {
        const callbacks = [];
        const signal = function(...args) {
            for (const cb of callbacks) {
                try { cb(...args); } catch(e) { console.error('[Media] [Signal] ' + name + ' error:', e); }
            }
        };
        signal.connect = (cb) => {
            callbacks.push(cb);
            console.debug('[Media] [Signal] ' + name + ' connected, now has', callbacks.length, 'listeners');
        };
        signal.disconnect = (cb) => {
            const idx = callbacks.indexOf(cb);
            if (idx >= 0) callbacks.splice(idx, 1);
            console.debug('[Media] [Signal] ' + name + ' disconnected, now has', callbacks.length, 'listeners');
        };
        return signal;
    }

    // Saved settings from native (injected as placeholder, replaced at load time)
    const _savedSettings = JSON.parse('__SETTINGS_JSON__');

    // window.jmpInfo - settings and device info
    window.jmpInfo = {
        version: '__APP_VERSION__',
        deviceName: _savedSettings.deviceName || _savedSettings.deviceNameDefault,
        mode: 'desktop',
        userAgent: navigator.userAgent,
        scriptPath: '',
        supportedVideoCodecs: [],
        sections: [
            { key: 'playback', order: 0 },
            { key: 'audio', order: 1 },
            { key: 'transcode', order: 2 },
            { key: 'advanced', order: 3 }
        ],
        settings: {
            main: { enableMPV: true, fullscreen: false, userWebClient: '__SERVER_URL__' },
            playback: {
                hwdec: _savedSettings.hwdec || 'auto'
            },
            audio: {
                audioPassthrough: _savedSettings.audioPassthrough || '',
                audioExclusive: _savedSettings.audioExclusive || false,
                audioChannels: _savedSettings.audioChannels || ''
            },
            transcode: {
                forceTranscoding: !!_savedSettings.forceTranscoding,
                disabledVideoCodecs: _savedSettings.disabledVideoCodecs || []
            },
            advanced: {
                transparentTitlebar: _savedSettings.transparentTitlebar !== false,
                windowDecorations: __WINDOW_DECORATIONS__,
                hideScrollbar: _savedSettings.hideScrollbar !== false,
                logLevel: _savedSettings.logLevel || '',
                deviceName: _savedSettings.deviceName || ''
            }
        },
        settingsDescriptions: {
            playback: [
                { key: 'hwdec', displayName: 'Hardware Decoding', help: 'Hardware video decoding mode. Use "auto" for automatic detection or "no" to disable.', options: _savedSettings.hwdecOptions }
            ],
            audio: [
                { key: 'audioPassthrough', displayName: 'Audio Passthrough', help: 'Comma-separated list of codecs to pass through to the audio device (e.g. ac3,eac3,dts-hd,truehd). Leave empty to disable.', inputType: 'textarea' },
                { key: 'audioExclusive', displayName: 'Exclusive Audio Output', help: 'Take exclusive control of the audio device during playback. May reduce latency but prevents other apps from playing audio.' },
                { key: 'audioChannels', displayName: 'Audio Channel Layout', help: 'Force a specific channel layout. Leave empty for auto-detection.', options: [
                    { value: '', title: 'Auto' },
                    { value: 'stereo', title: 'Stereo' },
                    { value: '5.1', title: '5.1 Surround' },
                    { value: '7.1', title: '7.1 Surround' }
                ]}
            ],
            transcode: [
                { key: 'forceTranscoding', displayName: 'Force Transcoding', help: 'Always request a transcoded stream from the server, even when direct play would work.' },
                { key: 'disabledVideoCodecs', displayName: 'Disabled Video Codecs', help: 'Selected codecs will be transcoded by the server instead of played directly.', inputType: 'disabledCodecList', codecListSource: 'supportedVideoCodecs' }
            ],
            advanced: [
                { key: 'hideScrollbar', displayName: 'Hide Scrollbar', help: 'Hide scrollbars throughout the app. Scrolling with the wheel, trackpad, and keyboard still works. Requires restart.' },
                { key: 'deviceName', displayName: 'Device Name', help: 'Identifies this machine to the server. Leave blank to use the system hostname.', inputType: 'text', maxLength: 64, placeholder: _savedSettings.deviceNameDefault },
                { key: 'logLevel', displayName: 'Log Level', help: 'Set the application log verbosity level.', options: [
                    { value: '', title: 'Default (Info)' },
                    { value: 'verbose', title: 'Verbose' },
                    { value: 'debug', title: 'Debug' },
                    { value: 'warn', title: 'Warning' },
                    { value: 'error', title: 'Error' }
                ]}
            ]
        },
        settingsUpdate: [],
        settingsDescriptionsUpdate: []
    };

    // macOS-only: transparent titlebar toggle (shown first in Advanced section)
    if (navigator.platform.startsWith('Mac')) {
        jmpInfo.settingsDescriptions.advanced.unshift({
            key: 'transparentTitlebar',
            displayName: 'Transparent Titlebar',
            help: 'Overlay traffic light buttons on the window content instead of a separate titlebar. Requires restart.'
        });
    }

    const decorationValues = __WINDOW_DECORATION_OPTIONS__;
    if (decorationValues.length > 1) {
        const decorationTitles = {
            csd: 'In-app (client-side)',
            server: 'System (server-side)',
            serverThemed: 'System, themed (KDE)'
        };
        jmpInfo.settingsDescriptions.advanced.unshift({
            key: 'windowDecorations',
            displayName: 'Window Decorations',
            help: 'How the window titlebar is drawn. Changing requires restart.',
            options: [
                { value: null, title: 'Auto' },
                ...decorationValues.map((value) => ({ value, title: decorationTitles[value] || value }))
            ]
        });
    }

    // Player state
    const playerState = {
        position: 0,
        duration: 0,
        volume: 100,
        muted: false,
        paused: false
    };

    // --- Web "Subtitle Appearance" mirror ---------------------------------
    // jellyfin-web stores its per-device Subtitle Appearance under a localStorage
    // key like "<userId>-localplayersubtitleappearance3" and renders it with its
    // own HTML/CSS engine. Here mpv renders subtitles instead, bypassing that —
    // so read the panel and push equivalent mpv `sub-*` properties. Applied on
    // each playback start (the web value is the source of truth).
    function readWebSubtitleAppearance() {
        if (typeof localStorage === 'undefined') return null;
        try {
            // Entries are per-user ("<userId>-localplayersubtitleappearance3"),
            // and a shared device can hold several. Match the logged-in user
            // when the web client can tell us who that is; treat "no entry" as
            // defaults ({}) so a user switch resets every field. Fall back to
            // the first match only when the user id is unavailable.
            const uid = window.ApiClient && typeof window.ApiClient.getCurrentUserId === 'function'
                ? window.ApiClient.getCurrentUserId()
                : null;
            let fallback = null;
            for (let i = 0; i < localStorage.length; i++) {
                const k = localStorage.key(i);
                if (!k || !/localplayersubtitleappearance/i.test(k)) continue;
                if (uid) {
                    if (k.indexOf(uid) === 0) return JSON.parse(localStorage.getItem(k) || '{}');
                } else if (fallback === null) {
                    fallback = k;
                }
            }
            return fallback !== null ? JSON.parse(localStorage.getItem(fallback) || '{}') : {};
        } catch (e) {
            console.error('[Media] subtitle appearance read failed:', e);
        }
        return null;
    }

    function applyWebSubtitleAppearance() {
        const a = readWebSubtitleAppearance();
        if (!a || !window.jmpNative || !window.jmpNative.setSettingValue) return;
        const set = (key, val) => window.jmpNative.setSettingValue('playback', key, String(val));

        // Text size: map jellyfin-web's token to an mpv sub-scale multiplier.
        // Calibrated so web "Normal" ('') ~ 0.5 (≈ the web client's rendered size).
        const SIZE = { extrasmall: 0.28, smaller: 0.35, small: 0.42, '': 0.5, large: 0.62, larger: 0.8, extralarge: 1.05 };
        set('subtitleSize', SIZE[a.textSize] != null ? SIZE[a.textSize] : 0.5);

        // Vertical position: web "line number" (negative = up from bottom) ->
        // mpv sub-pos (100 = bottom, lower = higher). Calibrated so the web
        // default (-3) lands near sub-pos 95.
        const vp = parseInt(a.verticalPosition, 10);
        set('subtitlePos', Math.max(0, Math.min(150, Math.round(100 + (isNaN(vp) ? -3 : vp) * (5 / 3)))));

        // Text color — hex passes straight through to mpv; unset falls back to
        // mpv's default white so a cleared panel takes effect without restart.
        set('subtitleColor', a.textColor || '#ffffff');

        // Text weight.
        set('subtitleBold', a.textWeight === 'bold');

        // Font: jellyfin-web stores a token (e.g. 'typewriter'), not a usable
        // family name — map each to a real Windows font mpv can resolve.
        // '' (Default) and unmapped tokens reset to mpv's default family.
        const FONT = {
            typewriter: 'Courier New',
            print: 'Times New Roman',
            console: 'Consolas',
            casual: 'Comic Sans MS',
            cursive: 'Segoe Script'
        };
        set('subtitleFont', FONT[String(a.font || '').toLowerCase()] || 'sans-serif');

        // Text background box ('transparent' -> disable the box).
        set('subtitleBackColor', (a.textBackground && a.textBackground !== 'transparent') ? a.textBackground : '#00000000');

        // Drop-shadow presets -> mpv shadow offset + outline size.
        const SHADOW = {
            dropshadow: { shadow: 0, border: 3 },
            raised: { shadow: 2, border: 2 },
            depressed: { shadow: 2, border: 2 },
            uniform: { shadow: 0, border: 3 },
            none: { shadow: 0, border: 0 }
        };
        const sh = SHADOW[(a.dropShadow || 'dropshadow').toLowerCase()] || SHADOW.dropshadow;
        set('subtitleShadowOffset', sh.shadow);
        set('subtitleBorderSize', sh.border);
    }

    // window.api.player - MPV control API
    window.api = {
        player: {
            // Signals (Qt-style)
            playing: createSignal('playing'),
            paused: createSignal('paused'),
            finished: createSignal('finished'),
            stopped: createSignal('stopped'),
            canceled: createSignal('canceled'),
            error: createSignal('error'),
            buffering: createSignal('buffering'),
            seeking: createSignal('seeking'),
            positionUpdate: createSignal('positionUpdate'),
            updateDuration: createSignal('updateDuration'),
            stateChanged: createSignal('stateChanged'),
            videoPlaybackActive: createSignal('videoPlaybackActive'),
            windowVisible: createSignal('windowVisible'),
            onVideoRecangleChanged: createSignal('onVideoRecangleChanged'),
            onMetaData: createSignal('onMetaData'),

            // Methods
            load(url, options, streamdata, videoStream, audioStream, subtitleStream, externalAudioUrl, externalSubUrl, callback) {
                console.debug('[Media] player.load:', url);
                if (callback) {
                    // Wait for playing signal before calling callback
                    const onPlaying = () => {
                        this.playing.disconnect(onPlaying);
                        this.error.disconnect(onError);
                        callback();
                    };
                    const onError = () => {
                        this.playing.disconnect(onPlaying);
                        this.error.disconnect(onError);
                        callback();
                    };
                    this.playing.connect(onPlaying);
                    this.error.connect(onError);
                }
                // Mirror the web client's Subtitle Appearance into mpv for this
                // playback (size, color, weight, position, shadow, font, background).
                applyWebSubtitleAppearance();
                if (window.jmpNative && window.jmpNative.playerLoad) {
                    const metadataJson = streamdata?.metadata ? JSON.stringify(streamdata.metadata) : '{}';
                    window.jmpNative.playerLoad(url, options.startMilliseconds, videoStream, audioStream, subtitleStream, metadataJson, externalAudioUrl || '', externalSubUrl || '', !!options.isInfiniteStream);
                }
            },
            stop() {
                console.debug('[Media] player.stop');
                if (window.jmpNative) window.jmpNative.playerStop();
            },
            pause() {
                console.debug('[Media] player.pause');
                if (window.jmpNative) window.jmpNative.playerPause();
                playerState.paused = true;
            },
            play() {
                console.debug('[Media] player.play');
                if (window.jmpNative) window.jmpNative.playerPlay();
                playerState.paused = false;
            },
            seekTo(ms) {
                console.debug('[Media] player.seekTo:', ms);
                if (window.jmpNative) window.jmpNative.playerSeek(ms);
            },
            setVolume(vol) {
                console.debug('[Media] player.setVolume:', vol);
                playerState.volume = vol;
                if (window.jmpNative) window.jmpNative.playerSetVolume(vol);
            },
            setMuted(muted) {
                console.debug('[Media] player.setMuted:', muted);
                playerState.muted = muted;
                if (window.jmpNative) window.jmpNative.playerSetMuted(muted);
            },
            setPlaybackRate(rate) {
                console.debug('[Media] player.setPlaybackRate:', rate);
                if (window.jmpNative) window.jmpNative.playerSetSpeed(rate);
            },
            setSubtitleStream(index) {
                console.debug('[Media] player.setSubtitleStream:', index);
                if (window.jmpNative) window.jmpNative.playerSetSubtitle(index);
            },
            addSubtitleStream(url) {
                console.debug('[Media] player.addSubtitleStream:', url);
                if (window.jmpNative) window.jmpNative.playerAddSubtitle(url);
            },
            setAudioStream(index) {
                console.debug('[Media] player.setAudioStream:', index);
                if (window.jmpNative) window.jmpNative.playerSetAudio(index);
            },
            addAudioStream(url) {
                console.debug('[Media] player.addAudioStream:', url);
                if (window.jmpNative) window.jmpNative.playerAddAudio(url);
            },
            setSubtitleDelay(ms) {
                console.debug('[Media] player.setSubtitleDelay:', ms);
                if (window.jmpNative) window.jmpNative.playerSetSubtitleDelay(ms / 1000.0);
            },
            setAudioDelay(ms) {
                console.debug('[Media] player.setAudioDelay:', ms);
                if (window.jmpNative) window.jmpNative.playerSetAudioDelay(ms / 1000.0);
            },
            setAspectMode(mode) {
                console.debug('[Media] player.setAspectMode:', mode);
                if (window.jmpNative) window.jmpNative.playerSetAspectMode(mode);
            },
            setVideoRectangle(x, y, w, h) {
                // No-op for now, we always render fullscreen
            },
            getPosition(callback) {
                if (callback) callback(playerState.position);
                return playerState.position;
            },
            getDuration(callback) {
                if (callback) callback(playerState.duration);
                return playerState.duration;
            },
        },
        system: {
            openExternalUrl(url) {
                window.open(url, '_blank');
            },
            exit() {
                if (window.jmpNative) window.jmpNative.appExit();
            },
            cancelServerConnectivity() {
                if (window.jmpCheckServerConnectivity && window.jmpCheckServerConnectivity.abort) {
                    window.jmpCheckServerConnectivity.abort();
                }
            }
        },
        settings: {
            setValue(section, key, value, callback) {
                if (window.jmpNative && window.jmpNative.setSettingValue) {
                    let serialized;
                    if (value === null)                  serialized = null;
                    else if (typeof value === 'boolean') serialized = value ? 'true' : 'false';
                    else if (Array.isArray(value))       serialized = JSON.stringify(value);
                    else                                 serialized = String(value);
                    window.jmpNative.setSettingValue(section, key, serialized);
                }
                if (callback) callback();
            },
            sectionValueUpdate: createSignal('sectionValueUpdate'),
            groupUpdate: createSignal('groupUpdate')
        },
        input: {
            // Signals for media session control commands
            hostInput: createSignal('hostInput'),
            positionSeek: createSignal('positionSeek'),
            rateChanged: createSignal('rateChanged'),
            volumeChanged: createSignal('volumeChanged'),

            executeActions() {}
        }
    };

    // Expose signal emitter for native code
    window._nativeEmit = function(signal, ...args) {
        console.debug('[Media] _nativeEmit called with signal:', signal, 'args:', args);
        if (window.api && window.api.player && window.api.player[signal]) {
            console.debug('[Media] Firing signal:', signal);
            window.api.player[signal](...args);
        } else {
            console.error('[Media] Signal not found:', signal, 'api exists:', !!window.api);
        }
    };
    window._nativeFullscreenChanged = function(fullscreen) {
        window._isFullscreen = fullscreen;
        const player = window._mpvVideoPlayerInstance;
        if (player && player.events) {
            player.events.trigger(player, 'fullscreenchange');
        }
    };
    window._nativePictureInPictureChanged = function(active) {
        window._isPictureInPicture = !!active;
        const player = window._mpvVideoPlayerInstance;
        if (player && player.events) {
            player.events.trigger(player, 'pictureinpicturechange');
        }
    };

    // Dragging the empty video area while in borderless PiP initiates an
    // OS-native window move; interactive controls and OSD bars stay clickable.
    const PIP_NON_DRAG_SELECTOR = [
        'button', 'a', 'input', 'select', 'textarea', 'label',
        '[role="button"]', '[role="slider"]', '.mdl-slider',
        '.videoOsdBottom', '.skinHeader', '.dialog', '.actionSheet',
        '.focuscontainer-dialog'
    ].join(',');
    document.addEventListener('mousedown', (e) => {
        if (!window._isPictureInPicture || e.button !== 0 || !window.jmpNative?.startWindowMove) {
            return;
        }
        if (typeof e.target?.closest === 'function' && e.target.closest(PIP_NON_DRAG_SELECTOR)) {
            return;
        }
        e.preventDefault();
        window.jmpNative.startWindowMove();
    });
    window._nativeUpdatePosition = function(ms) {
        playerState.position = ms;
        window.api.player.positionUpdate(ms);
    };
    window._nativeUpdateDuration = function(ms) {
        playerState.duration = ms;
        window.api.player.updateDuration(ms);
    };
    // Native emitters for media session control commands
    window._nativeHostInput = function(actions) {
        console.debug('[Media] _nativeHostInput:', actions);
        window.api.input.hostInput(actions);
    };
    window._nativeSetRate = function(rate) {
        console.debug('[Media] _nativeSetRate:', rate);
        window.api.input.rateChanged(rate);
    };
    window._nativeSeek = function(positionMs) {
        console.debug('[Media] _nativeSeek:', positionMs);
        window.api.input.positionSeek(positionMs);
    };

    // window.NativeShell - app info and plugins
    const plugins = ['mpvVideoPlayer', 'mpvAudioPlayer', 'inputPlugin'];
    for (const plugin of plugins) {
        window[plugin] = () => window['_' + plugin];
    }

    // The server settings.json named when this page loaded; onLocalUserSignedIn
    // moves it to each newly signed-in server.
    let savedServerUrl = jmpInfo.settings.main.userWebClient || '';

    window.NativeShell = {
        openUrl(url, target) {
            window.api.system.openExternalUrl(url);
        },
        downloadFile(info) {
            window.api.system.openExternalUrl(info.url);
        },
        openClientSettings() {
            window.jmpNative.openClientSettings();
        },
        // jellyfin-web calls this after every sign-in, once window.ApiClient is
        // the signed-in server's client. Saving that server's address makes a
        // server chosen in Select Server open on the next launch; without it the
        // address from the first connect is loaded forever. A failure here must
        // never break the sign-in itself.
        onLocalUserSignedIn(user) {
            try {
                const apiClient = window.ApiClient;
                if (!user || !apiClient || apiClient.serverId() !== user.ServerId) {
                    return Promise.resolve();
                }
                const address = String(apiClient.serverAddress() || '');
                const trimmed = (url) => url.replace(/\/+$/, '');
                if (address && trimmed(address) !== trimmed(savedServerUrl)
                        && window.jmpNative && window.jmpNative.saveServerUrl) {
                    window.jmpNative.saveServerUrl(address);
                    savedServerUrl = address;
                    console.info('[Media] Saved signed-in server for the next launch: ' + address);
                }
            } catch (e) {
                console.error('[Media] Could not save the signed-in server:', e);
            }
            return Promise.resolve();
        },
        getPlugins() {
            return plugins;
        }
    };

    // Device profile for direct play. Built in Rust at startup from mpv's
    // actual decoder/demuxer/protocol support and injected here as a JSON
    // literal (JSON is a subset of JS object syntax, so no parse needed).
    const _deviceProfile = __DEVICE_PROFILE_JSON__;
    const detectedVideoCodecs = new Set(
        _deviceProfile.DirectPlayProfiles
            .filter((profile) => profile.Type === 'Video')
            .flatMap((profile) => (profile.VideoCodec || '').split(','))
            .map((codec) => codec.trim().toLowerCase())
            .filter(Boolean)
    );
    window.jmpInfo.supportedVideoCodecs = ['hevc', 'av1', 'vp9']
        .filter((codec) => detectedVideoCodecs.has(codec));

    function filterCodecCsv(codecs, disabledCodecs) {
        return codecs
            .split(',')
            .filter((codec) => !disabledCodecs.has(codec.trim().toLowerCase()))
            .join(',');
    }

    function filterVideoProfiles(profiles, disabledCodecs) {
        return profiles.flatMap((profile) => {
            if (profile.Type !== 'Video') return [profile];
            const codecs = filterCodecCsv(profile.VideoCodec || '', disabledCodecs);
            // An empty codec restriction can mean "any codec" to the server.
            return codecs ? [{ ...profile, VideoCodec: codecs }] : [];
        });
    }

    function buildEffectiveDeviceProfile() {
        const settings = window.jmpInfo.settings.transcode;
        const disabledCodecs = new Set(
            settings.disabledVideoCodecs.map((codec) => codec.trim().toLowerCase())
        );

        return {
            ..._deviceProfile,
            DirectPlayProfiles: settings.forceTranscoding
                ? _deviceProfile.DirectPlayProfiles.filter((profile) => profile.Type === 'Photo')
                : filterVideoProfiles(_deviceProfile.DirectPlayProfiles, disabledCodecs),
            TranscodingProfiles: filterVideoProfiles(
                // Preserve the TS-only video target used by the native
                // profile builder when forced transcoding is enabled.
                _deviceProfile.TranscodingProfiles.filter((profile) => (
                    !settings.forceTranscoding || profile.Type !== 'Video' || profile.Container !== 'mp4'
                )),
                disabledCodecs
            )
        };
    }

    window.NativeShell.AppHost = {
        init() {
            return Promise.resolve({
                deviceName: jmpInfo.deviceName,
                appName: 'Jellium Desktop',
                appVersion: jmpInfo.version
            });
        },
        getDefaultLayout() {
            return jmpInfo.mode;
        },
        supports(command) {
            const features = [
                'fileinput', 'filedownload', 'displaylanguage', 'htmlaudioautoplay',
                'htmlvideoautoplay', 'externallinks', 'multiserver',
                'fullscreenchange', 'remotevideo', 'displaymode',
                'exitmenu', 'clientsettings', 'subtitleappearancesettings'
            ];
            return features.includes(command.toLowerCase());
        },
        getDeviceProfile: buildEffectiveDeviceProfile,
        getSyncProfile: buildEffectiveDeviceProfile,
        appName() { return 'Jellium Desktop'; },
        appVersion() { return jmpInfo.version; },
        deviceName() { return jmpInfo.deviceName; },
        exit() { window.api.system.exit(); }
    };

    window.initCompleted = Promise.resolve();
    window.apiPromise = Promise.resolve(window.api);

    // Observe <meta name="theme-color"> for titlebar color sync.
    // jellyfin-web's themeManager.js updates this tag when the user switches themes.
    function sendThemeColor(color) {
        if (color && window.jmpNative && window.jmpNative.themeColor) {
            window.jmpNative.themeColor(color);
        }
    }

    function observeThemeColorMeta(meta) {
        sendThemeColor(meta.content);
        new MutationObserver(() => sendThemeColor(meta.content))
            .observe(meta, { attributes: true, attributeFilter: ['content'] });
    }

    document.addEventListener('DOMContentLoaded', () => {
        // Inject CSS to hide cursor when jellyfin-web signals mouse idle.
        // jellyfin-web adds 'mouseIdle' to body after inactivity during video playback.
        // This CSS makes CEF report CT_NONE so the native side can hide the OS cursor.
        const style = document.createElement('style');
        let css = 'body.mouseIdle, body.mouseIdle * { cursor: none !important; }';
        css += '\n@keyframes mpv-video-zoomin { from { transform: scale3d(0.2, 0.2, 0.2); opacity: 0.6; } to { transform: none; opacity: initial; } }';

        // Hide scrollbars app-wide (scroll still works via wheel/trackpad/keys).
        if (jmpInfo.settings.advanced.hideScrollbar) {
            css += '\n::-webkit-scrollbar, *::-webkit-scrollbar { width: 0 !important; height: 0 !important; display: none !important; }';
            css += '\nhtml { scrollbar-width: none !important; }';
        }

        // macOS: offset UI elements so traffic lights don't overlap content
        if (navigator.platform.startsWith('Mac') && jmpInfo.settings.advanced.transparentTitlebar) {
            css += '\n:root { --mac-titlebar-height: 22px; }';
            css += '\n.skinHeader { padding-top: var(--mac-titlebar-height) !important; }';
            css += '\n.mainAnimatedPage { top: var(--mac-titlebar-height) !important; }';
            css += '\n.touch-menu-la { padding-top: var(--mac-titlebar-height); }';
            // Dashboard uses MUI AppBar + Drawer instead of .skinHeader
            css += '\n.MuiAppBar-positionFixed { padding-top: var(--mac-titlebar-height) !important; }';
            css += '\n.MuiDrawer-paper { padding-top: var(--mac-titlebar-height) !important; }';
            // Dialog headers (e.g. client settings modal)
            css += '\n.formDialogHeader { padding-top: var(--mac-titlebar-height) !important; }';

            // Hide/show traffic lights with the video OSD.
            // jellyfin-web uses an internal Events.trigger() system (obj._callbacks),
            // not DOM events. Register directly on that callback structure.
            document._callbacks = document._callbacks || {};
            document._callbacks['SHOW_VIDEO_OSD'] = document._callbacks['SHOW_VIDEO_OSD'] || [];
            document._callbacks['SHOW_VIDEO_OSD'].push((_e, visible) => {
                if (window.jmpNative && window.jmpNative.setOsdVisible) {
                    window.jmpNative.setOsdVisible(!!visible);
                }
            });
        }

        style.textContent = css;
        document.head.appendChild(style);

        // Sync titlebar color with theme-color meta tag
        const meta = document.querySelector('meta[name="theme-color"]');
        if (meta) {
            observeThemeColorMeta(meta);
        } else {
            // Tag may be added dynamically — watch for it
            new MutationObserver((mutations, obs) => {
                for (const m of mutations) {
                    for (const node of m.addedNodes) {
                        if (node.nodeName === 'META' && node.name === 'theme-color') {
                            obs.disconnect();
                            observeThemeColorMeta(node);
                            return;
                        }
                    }
                }
            }).observe(document.head, { childList: true });
        }
    });

    console.debug('[Media] Native shim installed');
})();
