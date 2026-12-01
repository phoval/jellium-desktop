const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const baseSource = readFileSync(join(__dirname, '..', 'mpv-player-base.js'), 'utf8');
const videoSource = readFileSync(join(__dirname, '..', 'mpv-video-player.js'), 'utf8');

function createHarness(savedVolume = 1) {
    const calls = {
        setVolume: [],
        setSubtitleStream: [],
        addSubtitleStream: [],
        setSubtitleDelay: [],
    };
    const stored = { volume: savedVolume };
    const ctx = vm.createContext({
        console: { debug() {}, log() {}, warn() {}, error() {} },
        document: {
            getElementById() { return null; },
            querySelector() { return null; },
            createElement() { return { style: {} }; },
            head: { appendChild() {} },
        },
        window: null,
    });
    ctx.window = ctx;
    ctx.window.api = {
        player: {
            setVolume(v) { calls.setVolume.push(v); },
            setMuted() {},
            setSubtitleStream(id) { calls.setSubtitleStream.push(id); },
            addSubtitleStream(url) { calls.addSubtitleStream.push(url); },
            setSubtitleDelay(ms) { calls.setSubtitleDelay.push(ms); },
            setAspectMode() {},
            setVideoRectangle() {},
        },
    };
    vm.runInContext(baseSource, ctx);
    vm.runInContext(videoSource, ctx);

    const appSettings = {
        get(k) { return stored[k]; },
        set(k, v) { stored[k] = v; },
    };
    const events = { trigger() {} };
    const player = new ctx.window._mpvVideoPlayer({
        events,
        appHost: {},
        appSettings,
        loading: { show() {}, hide() {} },
        appRouter: { showVideoOsd() {} },
        globalize: { translate: (s) => s },
        dashboard: {},
        playbackManager: {},
    });
    return { player, calls, stored };
}

test('saved volume avoids IEEE-754 float artifacts (issue #650)', () => {
    for (const level of [29, 55, 56, 57, 58, 100]) {
        const { player, calls } = createHarness(level / 100);
        assert.equal(player.getVolume(), level);
        assert.equal(Number.isInteger(player.getVolume()), true);
        assert.deepEqual(calls.setVolume, [level]);
    }
    const { player } = createHarness(1);
    player.setVolume(56.00000000000001);
    assert.equal(player.getVolume(), 56);
    player.setVolume(-10);
    assert.equal(player.getVolume(), 0);
    player.setVolume(150);
    assert.equal(player.getVolume(), 100);
    player.setVolume(NaN);
    assert.equal(player.getVolume(), 100);
});

test('external subtitles are deduplicated instead of re-added to mpv (issue #390)', () => {
    const { player, calls } = createHarness(1);
    const mediaSource = {
        DefaultAudioStreamIndex: 1,
        DefaultSubtitleStreamIndex: 4,
        MediaStreams: [
            { Index: 0, Type: 'Video', IsExternal: false },
            { Index: 1, Type: 'Audio', IsExternal: false },
            { Index: 2, Type: 'Subtitle', IsExternal: false },
            { Index: 3, Type: 'Subtitle', IsExternal: false },
            { Index: 4, Type: 'Subtitle', IsExternal: true, DeliveryMethod: 'External', DeliveryUrl: 'https://jf/sub-en.srt' },
            { Index: 5, Type: 'Subtitle', IsExternal: true, DeliveryMethod: 'External', DeliveryUrl: 'https://jf/sub-fr.srt' },
        ],
    };
    player._currentPlayOptions = { mediaSource, playMethod: 'DirectPlay' };
    const resolved = player._resolveTracks(player._currentPlayOptions);
    assert.equal(resolved.externalSubUrl, 'https://jf/sub-en.srt');

    // Re-selecting the initially loaded external sub selects track 3 (2 embedded + 1), never re-adds.
    player.setSubtitleStreamIndex(4);
    assert.deepEqual(calls.addSubtitleStream, []);
    assert.deepEqual(calls.setSubtitleStream, [3]);

    // Switching to a second external sub adds it once (assigned track 4).
    player.setSubtitleStreamIndex(5);
    assert.deepEqual(calls.addSubtitleStream, ['https://jf/sub-fr.srt']);

    // Turning subs off, then toggling back to either external sub reuses track IDs without re-adding.
    player.setSubtitleStreamIndex(-1);
    player.setSubtitleStreamIndex(5);
    player.setSubtitleStreamIndex(4);
    assert.deepEqual(calls.addSubtitleStream, ['https://jf/sub-fr.srt']);
    assert.deepEqual(calls.setSubtitleStream, [3, 0, 4, 3]);
});

test('Picture-in-Picture feature, aspect ratio, toggle, and dialog cleanup', () => {
    const { player } = createHarness(1);
    assert.equal(player.supports('PictureInPicture'), false);

    // Enable native PiP binding on a fresh harness
    const pipCalls = [];
    const ctx = vm.createContext({
        console: { debug() {}, log() {}, warn() {}, error() {} },
        document: {
            getElementById() { return null; },
            querySelector() { return null; },
            createElement() { return { style: {} }; },
            head: { appendChild() {} },
            body: { classList: { remove() {}, add() {} } },
        },
        window: null,
    });
    ctx.window = ctx;
    ctx.window.jmpNative = {
        setPictureInPicture(enabled, ratio) { pipCalls.push({ enabled, ratio }); },
        playerOsdActive() {},
    };
    ctx.window.api = {
        player: {
            setVolume() {},
            setMuted() {},
            stop() {},
            setVideoRectangle() {},
        },
    };
    vm.runInContext(baseSource, ctx);
    vm.runInContext(videoSource, ctx);
    const pipPlayer = new ctx.window._mpvVideoPlayer({
        events: { trigger() {} },
        appHost: {},
        appSettings: { get() { return 1; }, set() {} },
        loading: { show() {}, hide() {} },
        appRouter: { showVideoOsd() {} },
        globalize: { translate: (s) => s },
        dashboard: {},
        playbackManager: {},
    });

    assert.equal(pipPlayer.supports('PictureInPicture'), true);
    pipPlayer._currentPlayOptions = {
        mediaSource: { MediaStreams: [{ Type: 'Video', AspectRatio: '21:9', Width: 3840, Height: 1600 }] },
    };
    pipPlayer.togglePictureInPicture();
    assert.deepEqual(pipCalls, [{ enabled: true, ratio: 21 / 9 }]);

    // Fallback to Width / Height when AspectRatio is absent
    pipPlayer._currentPlayOptions = {
        mediaSource: { MediaStreams: [{ Type: 'Video', Width: 1080, Height: 1920 }] },
    };
    ctx.window._isPictureInPicture = true;
    pipPlayer.removeMediaDialog();
    assert.deepEqual(pipCalls[1], { enabled: false, ratio: 1080 / 1920 });
});

test('subtitle offset is enabled for embedded and external mpv subtitles, not burned-in or off (issue #680)', () => {
    const ctx = vm.createContext({
        console: { debug() {}, log() {}, warn() {}, error() {} },
        document: {
            getElementById() { return null; },
            querySelector() { return null; },
            createElement() { return { style: {} }; },
            head: { appendChild() {} },
        },
        window: null,
    });
    ctx.window = ctx;
    ctx.window.api = {
        player: {
            setVolume() {},
            setMuted() {},
            setSubtitleDelay() {},
        },
    };
    vm.runInContext(baseSource, ctx);
    vm.runInContext(videoSource, ctx);

    let activeSubIdx = -1;
    const streams = new Map([
        [2, { Index: 2, Type: 'Subtitle', IsExternal: false, DeliveryMethod: 'Embed' }],
        [3, { Index: 3, Type: 'Subtitle', IsExternal: true, DeliveryMethod: 'External' }],
        [4, { Index: 4, Type: 'Subtitle', IsExternal: false, DeliveryMethod: 'Encode' }],
    ]);
    let origCalled = 0;
    const playbackManager = {
        _currentPlayer: null,
        getSubtitleStreamIndex() { return activeSubIdx; },
        getSubtitleStream(_player, idx) { return streams.get(idx) || null; },
        canHandleOffsetOnCurrentSubtitle() {
            origCalled += 1;
            const s = streams.get(activeSubIdx);
            return Boolean(s && s.DeliveryMethod === 'External');
        },
    };

    const player = new ctx.window._mpvVideoPlayer({
        events: { trigger() {} },
        appHost: {},
        appSettings: { get() { return 1; }, set() {} },
        loading: { show() {}, hide() {} },
        appRouter: { showVideoOsd() {} },
        globalize: { translate: (s) => s },
        dashboard: {},
        playbackManager,
    });
    playbackManager._currentPlayer = player;

    // Off -> false
    activeSubIdx = -1;
    assert.equal(playbackManager.canHandleOffsetOnCurrentSubtitle(player), false);

    // Embedded -> true (fixes #680)
    activeSubIdx = 2;
    assert.equal(playbackManager.canHandleOffsetOnCurrentSubtitle(player), true);
    assert.equal(playbackManager.canHandleOffsetOnCurrentSubtitle(), true);

    // External -> true
    activeSubIdx = 3;
    assert.equal(playbackManager.canHandleOffsetOnCurrentSubtitle(player), true);

    // Burned-in (Encode) -> false
    activeSubIdx = 4;
    assert.equal(playbackManager.canHandleOffsetOnCurrentSubtitle(player), false);

    // Other players delegate to original jellyfin-web implementation
    activeSubIdx = 2;
    assert.equal(playbackManager.canHandleOffsetOnCurrentSubtitle({ id: 'htmlvideoplayer' }), false);
    assert.equal(origCalled, 1);
});
