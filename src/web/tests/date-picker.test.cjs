const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const pickerSource = readFileSync(join(__dirname, '..', 'date-picker.js'), 'utf8');

function createHarness() {
    const docListeners = [];
    const ctx = vm.createContext({
        console: { debug() {}, log() {}, warn() {}, error() {} },
        navigator: { language: 'en-US' },
        Intl,
        Date,
        Event: class FakeEvent {
            constructor(type, opts) {
                this.type = type;
                this.bubbles = Boolean(opts && opts.bubbles);
            }
        },
        getComputedStyle(el) {
            return el._style || {
                fontSize: '14px',
                paddingRight: '4px',
                borderRightWidth: '1px',
                paddingLeft: '4px',
                borderLeftWidth: '1px',
                direction: 'ltr',
            };
        },
        document: {
            addEventListener(type, fn, capture) {
                docListeners.push({ type, fn, capture });
            },
            removeEventListener() {},
            activeElement: null,
        },
        window: null,
        __JELLIUM_DATE_PICKER_TEST__: true,
    });
    ctx.window = ctx;
    vm.runInContext(pickerSource, ctx);
    return { api: ctx.window.__JELLIUM_DATE_PICKER_TEST__, docListeners };
}

test('date-picker ISO parsing, validation, and formatting', () => {
    const { api } = createHarness();
    assert.deepEqual({ ...api.parseIsoDate('2024-02-29') }, { year: 2024, month: 2, day: 29 });
    assert.equal(api.parseIsoDate('2023-02-29'), null);
    assert.equal(api.parseIsoDate('2026-13-01'), null);
    assert.equal(api.parseIsoDate('not-a-date'), null);
    assert.equal(api.parseIsoDate(''), null);
    assert.equal(api.formatIsoDate(2026, 3, 5), '2026-03-05');
    assert.equal(api.formatIsoDate(95, 1, 9), '0095-01-09');
});

test('date-picker month and day shifting handles month-end clamping and leap years', () => {
    const { api } = createHarness();
    assert.deepEqual({ ...api.shiftMonths({ year: 2024, month: 1, day: 31 }, 1) }, { year: 2024, month: 2, day: 29 });
    assert.deepEqual({ ...api.shiftMonths({ year: 2023, month: 1, day: 31 }, 1) }, { year: 2023, month: 2, day: 28 });
    assert.deepEqual({ ...api.shiftMonths({ year: 2026, month: 1, day: 15 }, -1) }, { year: 2025, month: 12, day: 15 });
    assert.deepEqual({ ...api.shiftDays({ year: 2024, month: 2, day: 28 }, 1) }, { year: 2024, month: 2, day: 29 });
    assert.deepEqual({ ...api.shiftDays({ year: 2024, month: 3, day: 1 }, -1) }, { year: 2024, month: 2, day: 29 });
});

test('date-picker indicator hit zone distinguishes calendar icon from text segments', () => {
    const { api } = createHarness();
    const ltrInput = {
        tagName: 'INPUT',
        type: 'date',
        disabled: false,
        readOnly: false,
        getBoundingClientRect: () => ({ left: 100, right: 300, width: 200, top: 50, bottom: 80 }),
        _style: { fontSize: '14px', paddingRight: '4px', borderRightWidth: '1px', direction: 'ltr' },
    };
    assert.equal(api.isDateInput(ltrInput), true);
    assert.equal(api.isDateInput({ ...ltrInput, disabled: true }), false);
    assert.equal(api.isDateInput({ ...ltrInput, readOnly: true }), false);
    assert.equal(api.isDateInput({ ...ltrInput, type: 'text' }), false);

    // Click near right edge (calendar icon) -> intercepted
    assert.equal(api.isIndicatorClick(ltrInput, { clientX: 290 }), true);
    // Click on date text segments -> left free for typing
    assert.equal(api.isIndicatorClick(ltrInput, { clientX: 140 }), false);

    // RTL puts indicator on left edge
    const rtlInput = {
        ...ltrInput,
        _style: { fontSize: '14px', paddingLeft: '4px', borderLeftWidth: '1px', direction: 'rtl' },
    };
    assert.equal(api.isIndicatorClick(rtlInput, { clientX: 110 }), true);
    assert.equal(api.isIndicatorClick(rtlInput, { clientX: 280 }), false);
});
