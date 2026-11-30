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
