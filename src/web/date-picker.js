// In-page replacement for the native <input type="date"> popup on backends
// where CEF's windowless popup widget (PET_POPUP) cannot stay open (Windows, X11).
(function () {
    var openState = null;

    function isDateInput(el) {
        return Boolean(
            el
            && el.tagName === 'INPUT'
            && el.type === 'date'
            && !el.disabled
            && !el.readOnly
        );
    }

    function pad2(n) {
        return n < 10 ? '0' + n : String(n);
    }

    function pad4(n) {
        var s = String(n);
        while (s.length < 4) s = '0' + s;
        return s;
    }

    function parseIsoDate(str) {
        if (typeof str !== 'string') return null;
        var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(str.trim());
        if (!m) return null;
        var y = parseInt(m[1], 10);
        var mo = parseInt(m[2], 10);
        var d = parseInt(m[3], 10);
        if (mo < 1 || mo > 12 || d < 1 || d > 31) return null;
        var dt = new Date(y, mo - 1, d);
        if (dt.getFullYear() !== y || dt.getMonth() !== mo - 1 || dt.getDate() !== d) return null;
        return { year: y, month: mo, day: d };
    }

    function formatIsoDate(y, mo, d) {
        return pad4(y) + '-' + pad2(mo) + '-' + pad2(d);
    }

    function compareDates(a, b) {
        if (a.year !== b.year) return a.year - b.year;
        if (a.month !== b.month) return a.month - b.month;
        return a.day - b.day;
    }

    function daysInMonth(year, month) {
        return new Date(year, month, 0).getDate();
    }

    function todayDate() {
        var now = new Date();
        return {
            year: now.getFullYear(),
            month: now.getMonth() + 1,
            day: now.getDate(),
        };
    }

    function shiftDays(date, delta) {
        var dt = new Date(date.year, date.month - 1, date.day + delta);
        return {
            year: dt.getFullYear(),
            month: dt.getMonth() + 1,
            day: dt.getDate(),
        };
    }

    function shiftMonths(date, delta) {
        var total = (date.year * 12 + (date.month - 1)) + delta;
        var year = Math.floor(total / 12);
        var month = ((total % 12) + 12) % 12 + 1;
        var day = Math.min(date.day, daysInMonth(year, month));
        return { year: year, month: month, day: day };
    }

    function getLocale() {
        return (typeof navigator !== 'undefined' && navigator.language) || 'en-US';
    }

    function getFirstDayOfWeek(locale) {
        try {
            if (typeof Intl !== 'undefined' && typeof Intl.Locale === 'function') {
                var loc = new Intl.Locale(locale);
                var info = typeof loc.getWeekInfo === 'function' ? loc.getWeekInfo() : loc.weekInfo;
                if (info && typeof info.firstDay === 'number') {
                    // Intl firstDay: 1=Monday .. 7=Sunday -> JS getDay(): 0=Sunday .. 6=Saturday
                    return info.firstDay % 7;
                }
            }
        } catch (_) {}
        return 1;
    }

    function getWeekdayLabels(locale, firstDay) {
        var labels = [];
        // 2024-01-07 is a Sunday (getDay() === 0).
        var fmt = typeof Intl !== 'undefined' && typeof Intl.DateTimeFormat === 'function'
            ? new Intl.DateTimeFormat(locale, { weekday: 'short' })
            : null;
        var fallback = ['Su', 'Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa'];
        for (var i = 0; i < 7; i++) {
            var dow = (firstDay + i) % 7;
            if (fmt) {
                labels.push(fmt.format(new Date(2024, 0, 7 + dow)));
            } else {
                labels.push(fallback[dow]);
            }
        }
        return labels;
    }

    function getMonthLabel(locale, year, month, style) {
        try {
            if (typeof Intl !== 'undefined' && typeof Intl.DateTimeFormat === 'function') {
                return new Intl.DateTimeFormat(locale, { month: style || 'long' })
                    .format(new Date(year, month - 1, 1));
            }
        } catch (_) {}
        var fallback = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
        return fallback[month - 1] || String(month);
    }

    function getTodayLabel(locale) {
        try {
            if (typeof Intl !== 'undefined' && typeof Intl.RelativeTimeFormat === 'function') {
                var raw = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(0, 'day');
                return raw.charAt(0).toUpperCase() + raw.slice(1);
            }
        } catch (_) {}
        return 'Today';
    }

    function setInputValue(input, value) {
        var proto = typeof HTMLInputElement !== 'undefined' ? HTMLInputElement.prototype : null;
        var desc = proto ? Object.getOwnPropertyDescriptor(proto, 'value') : null;
        if (desc && typeof desc.set === 'function') {
            desc.set.call(input, value);
        } else {
            input.value = value;
        }
        input.dispatchEvent(new Event('input', { bubbles: true }));
        input.dispatchEvent(new Event('change', { bubbles: true }));
    }

    function isIndicatorClick(input, e) {
        var rect = input.getBoundingClientRect();
        var cs = getComputedStyle(input);
        var fontSize = parseFloat(cs.fontSize) || 14;
        var padRight = parseFloat(cs.paddingRight) || 0;
        var borderRight = parseFloat(cs.borderRightWidth) || 0;
        var padLeft = parseFloat(cs.paddingLeft) || 0;
        var borderLeft = parseFloat(cs.borderLeftWidth) || 0;
        var trailing = cs.direction === 'rtl' ? padLeft + borderLeft : padRight + borderRight;
        var zone = Math.min(rect.width, fontSize * 2 + trailing);
        if (cs.direction === 'rtl') {
            return e.clientX >= rect.left && e.clientX <= rect.left + zone;
        }
        return e.clientX <= rect.right && e.clientX >= rect.right - zone;
    }

    function closeOpen() {
        if (openState) openState.close();
    }

    function openPicker(input) {
        closeOpen();

        var locale = getLocale();
        var firstDay = getFirstDayOfWeek(locale);
        var weekdays = getWeekdayLabels(locale, firstDay);
        var today = todayDate();
        var selected = parseIsoDate(input.value);
        var minDate = parseIsoDate(input.min);
        var maxDate = parseIsoDate(input.max);
        var focused = selected
            ? { year: selected.year, month: selected.month, day: selected.day }
            : { year: today.year, month: today.month, day: today.day };
        var viewYear = focused.year;
        var viewMonth = focused.month;
        var mode = 'days'; // 'days' | 'months'

        function isOutOfRange(d) {
            if (minDate && compareDates(d, minDate) < 0) return true;
            if (maxDate && compareDates(d, maxDate) > 0) return true;
            return false;
        }

        var host = document.createElement('div');
        host.id = '_jdatepicker';
        host.style.cssText = 'position:fixed;left:0;top:0;width:100vw;height:100vh;z-index:2147483647';
        var shadow = host.attachShadow({ mode: 'closed' });

        var style = document.createElement('style');
        style.textContent =
            '*{margin:0;padding:0;box-sizing:border-box;user-select:none}' +
            '.bg{position:fixed;left:0;top:0;width:100vw;height:100vh}' +
            '.p{position:fixed;width:272px;background:#2b2b2b;border:1px solid #555;' +
              'border-radius:6px;padding:10px;font:13px/1.4 sans-serif;color:#e0e0e0;' +
              'box-shadow:0 4px 16px rgba(0,0,0,.5);outline:none}' +
            '.hdr{display:flex;align-items:center;justify-content:space-between;gap:4px;margin-bottom:8px}' +
            '.nav{width:26px;height:26px;border:none;border-radius:4px;background:transparent;' +
              'color:#d0d0d0;font-size:15px;cursor:pointer;display:flex;align-items:center;justify-content:center}' +
            '.nav:hover{background:#3d3d3d;color:#fff}' +
            '.ttl{flex:1;height:26px;border:none;border-radius:4px;background:transparent;' +
              'color:#f0f0f0;font:600 13px/1 sans-serif;cursor:pointer;text-transform:capitalize}' +
            '.ttl:hover{background:#3d3d3d}' +
            '.wk{display:grid;grid-template-columns:repeat(7,1fr);margin-bottom:4px;text-align:center;' +
              'font-size:11px;color:#9a9a9a;text-transform:capitalize}' +
            '.grid{display:grid;grid-template-columns:repeat(7,1fr);gap:2px}' +
            '.day{height:32px;border:1px solid transparent;border-radius:4px;background:transparent;' +
              'color:#e0e0e0;font:13px/1 sans-serif;cursor:pointer}' +
            '.day:hover:not(:disabled){background:#3d3d3d}' +
            '.day.out{color:#777}' +
            '.day.tod{border-color:#00a4dc}' +
            '.day.foc{outline:1px solid #888;outline-offset:-2px}' +
            '.day.sel{background:#00a4dc;color:#fff;font-weight:600;border-color:#00a4dc}' +
            '.day.sel:hover{background:#0093c6}' +
            '.day:disabled{color:#555;cursor:default;pointer-events:none}' +
            '.ym-bar{display:flex;align-items:center;justify-content:center;gap:6px;margin-bottom:8px}' +
            '.yr-in{width:76px;height:28px;padding:0 6px;border:1px solid #555;border-radius:4px;' +
              'background:#1f1f1f;color:#f0f0f0;font:600 13px/1 sans-serif;text-align:center;' +
              'user-select:text}' +
            '.mgrid{display:grid;grid-template-columns:repeat(3,1fr);gap:4px}' +
            '.mbtn{height:34px;border:1px solid transparent;border-radius:4px;background:transparent;' +
              'color:#e0e0e0;font:13px/1 sans-serif;cursor:pointer;text-transform:capitalize}' +
            '.mbtn:hover{background:#3d3d3d}' +
            '.mbtn.sel{background:#00a4dc;color:#fff;font-weight:600}' +
            '.ftr{display:flex;justify-content:space-between;margin-top:8px;padding-top:6px;' +
              'border-top:1px solid #404040}' +
            '.act{border:none;border-radius:4px;background:transparent;color:#4fc3f7;' +
              'font:12px/1 sans-serif;padding:5px 8px;cursor:pointer}' +
            '.act:hover{background:#3d3d3d}' +
            '.act:disabled{color:#555;cursor:default;pointer-events:none}';
        shadow.appendChild(style);

        var bg = document.createElement('div');
        bg.className = 'bg';
        shadow.appendChild(bg);

        var panel = document.createElement('div');
        panel.className = 'p';
        shadow.appendChild(panel);

        var done = false;
        function finish(newIso) {
            if (done) return;
            done = true;
            openState = null;
            window.removeEventListener('keydown', onKeyDown, true);
            window.removeEventListener('blur', onDismiss);
            window.removeEventListener('resize', onDismiss);
            document.removeEventListener('scroll', onDismiss, true);
            host.remove();
            if (newIso !== undefined && newIso !== input.value) {
                setInputValue(input, newIso);
            }
        }
        function onDismiss() { finish(undefined); }
        openState = { input: input, close: onDismiss };

        function renderDays() {
            panel.innerHTML = '';

            var hdr = document.createElement('div');
            hdr.className = 'hdr';

            var prevYr = document.createElement('button');
            prevYr.type = 'button';
            prevYr.className = 'nav';
            prevYr.textContent = '\u00AB';
            prevYr.addEventListener('click', function () {
                viewYear -= 1;
                focused = shiftMonths(focused, -12);
                render();
            });

            var prevMo = document.createElement('button');
            prevMo.type = 'button';
            prevMo.className = 'nav';
            prevMo.textContent = '\u2039';
            prevMo.addEventListener('click', function () {
                var shifted = shiftMonths({ year: viewYear, month: viewMonth, day: 1 }, -1);
                viewYear = shifted.year;
                viewMonth = shifted.month;
                focused = shiftMonths(focused, -1);
                render();
            });

            var title = document.createElement('button');
            title.type = 'button';
            title.className = 'ttl';
            title.textContent = getMonthLabel(locale, viewYear, viewMonth, 'long') + ' ' + viewYear;
            title.addEventListener('click', function () {
                mode = 'months';
                render();
            });

            var nextMo = document.createElement('button');
            nextMo.type = 'button';
            nextMo.className = 'nav';
            nextMo.textContent = '\u203A';
            nextMo.addEventListener('click', function () {
                var shifted = shiftMonths({ year: viewYear, month: viewMonth, day: 1 }, 1);
                viewYear = shifted.year;
                viewMonth = shifted.month;
                focused = shiftMonths(focused, 1);
                render();
            });

            var nextYr = document.createElement('button');
            nextYr.type = 'button';
            nextYr.className = 'nav';
            nextYr.textContent = '\u00BB';
            nextYr.addEventListener('click', function () {
                viewYear += 1;
                focused = shiftMonths(focused, 12);
                render();
            });

            hdr.appendChild(prevYr);
            hdr.appendChild(prevMo);
            hdr.appendChild(title);
            hdr.appendChild(nextMo);
            hdr.appendChild(nextYr);
            panel.appendChild(hdr);

            var wk = document.createElement('div');
            wk.className = 'wk';
            for (var i = 0; i < 7; i++) {
                var w = document.createElement('div');
                w.textContent = weekdays[i];
                wk.appendChild(w);
            }
            panel.appendChild(wk);

            var grid = document.createElement('div');
            grid.className = 'grid';
            var firstOfMonthDow = new Date(viewYear, viewMonth - 1, 1).getDay();
            var leading = (firstOfMonthDow - firstDay + 7) % 7;
            var start = shiftDays({ year: viewYear, month: viewMonth, day: 1 }, -leading);

            for (var c = 0; c < 42; c++) {
                var cellDate = shiftDays(start, c);
                var btn = document.createElement('button');
                btn.type = 'button';
                btn.className = 'day';
                if (cellDate.month !== viewMonth || cellDate.year !== viewYear) btn.classList.add('out');
                if (compareDates(cellDate, today) === 0) btn.classList.add('tod');
                if (compareDates(cellDate, focused) === 0) btn.classList.add('foc');
                if (selected && compareDates(cellDate, selected) === 0) btn.classList.add('sel');
                btn.textContent = String(cellDate.day);
                var disabled = isOutOfRange(cellDate);
                btn.disabled = disabled;
                if (!disabled) {
                    (function (d) {
                        btn.addEventListener('click', function () {
                            finish(formatIsoDate(d.year, d.month, d.day));
                        });
                    })(cellDate);
                }
                grid.appendChild(btn);
            }
            panel.appendChild(grid);

            var ftr = document.createElement('div');
            ftr.className = 'ftr';

            var clearBtn = document.createElement('button');
            clearBtn.type = 'button';
            clearBtn.className = 'act';
            clearBtn.textContent = '\u2715';
            clearBtn.addEventListener('click', function () { finish(''); });

            var todayBtn = document.createElement('button');
            todayBtn.type = 'button';
            todayBtn.className = 'act';
            todayBtn.textContent = getTodayLabel(locale);
            todayBtn.disabled = isOutOfRange(today);
            todayBtn.addEventListener('click', function () {
                finish(formatIsoDate(today.year, today.month, today.day));
            });

            ftr.appendChild(clearBtn);
            ftr.appendChild(todayBtn);
            panel.appendChild(ftr);
        }

        function renderMonths() {
            panel.innerHTML = '';

            var bar = document.createElement('div');
            bar.className = 'ym-bar';

            var prevYr = document.createElement('button');
            prevYr.type = 'button';
            prevYr.className = 'nav';
            prevYr.textContent = '\u2039';
            prevYr.addEventListener('click', function () {
                viewYear -= 1;
                render();
            });

            var yrInput = document.createElement('input');
            yrInput.type = 'text';
            yrInput.inputMode = 'numeric';
            yrInput.className = 'yr-in';
            yrInput.value = String(viewYear);
            yrInput.addEventListener('change', function () {
                var parsed = parseInt(yrInput.value, 10);
                if (parsed >= 1 && parsed <= 9999) {
                    viewYear = parsed;
                    focused = { year: viewYear, month: viewMonth, day: Math.min(focused.day, daysInMonth(viewYear, viewMonth)) };
                } else {
                    yrInput.value = String(viewYear);
                }
            });
            yrInput.addEventListener('keydown', function (e) {
                if (e.key === 'Enter') {
                    e.preventDefault();
                    e.stopPropagation();
                    var parsed = parseInt(yrInput.value, 10);
                    if (parsed >= 1 && parsed <= 9999) {
                        viewYear = parsed;
                        focused = { year: viewYear, month: viewMonth, day: Math.min(focused.day, daysInMonth(viewYear, viewMonth)) };
                    }
                    mode = 'days';
                    render();
                } else if (e.key === 'Escape') {
                    e.preventDefault();
                    e.stopPropagation();
                    mode = 'days';
                    render();
                }
            });

            var nextYr = document.createElement('button');
            nextYr.type = 'button';
            nextYr.className = 'nav';
            nextYr.textContent = '\u203A';
            nextYr.addEventListener('click', function () {
                viewYear += 1;
                render();
            });

            bar.appendChild(prevYr);
            bar.appendChild(yrInput);
            bar.appendChild(nextYr);
            panel.appendChild(bar);

            var mgrid = document.createElement('div');
            mgrid.className = 'mgrid';
            for (var m = 1; m <= 12; m++) {
                var mb = document.createElement('button');
                mb.type = 'button';
                mb.className = 'mbtn' + (m === viewMonth ? ' sel' : '');
                mb.textContent = getMonthLabel(locale, viewYear, m, 'short');
                (function (monthNum) {
                    mb.addEventListener('click', function () {
                        viewMonth = monthNum;
                        focused = {
                            year: viewYear,
                            month: viewMonth,
                            day: Math.min(focused.day, daysInMonth(viewYear, viewMonth)),
                        };
                        mode = 'days';
                        render();
                    });
                })(m);
                mgrid.appendChild(mb);
            }
            panel.appendChild(mgrid);
        }

        function render() {
            if (mode === 'months') renderMonths();
            else renderDays();
        }

        function moveFocus(next) {
            focused = next;
            viewYear = next.year;
            viewMonth = next.month;
            render();
        }

        function onKeyDown(e) {
            if (mode === 'months' && shadow.activeElement && shadow.activeElement.tagName === 'INPUT') {
                return;
            }
            if (e.key === 'Escape') {
                e.preventDefault();
                if (mode === 'months') {
                    mode = 'days';
                    render();
                } else {
                    finish(undefined);
                }
            } else if (e.key === 'Tab') {
                finish(undefined);
            } else if (mode === 'days') {
                if (e.key === 'ArrowLeft') { e.preventDefault(); moveFocus(shiftDays(focused, -1)); }
                else if (e.key === 'ArrowRight') { e.preventDefault(); moveFocus(shiftDays(focused, 1)); }
                else if (e.key === 'ArrowUp') { e.preventDefault(); moveFocus(shiftDays(focused, -7)); }
                else if (e.key === 'ArrowDown') { e.preventDefault(); moveFocus(shiftDays(focused, 7)); }
                else if (e.key === 'PageUp') { e.preventDefault(); moveFocus(shiftMonths(focused, e.shiftKey ? -12 : -1)); }
                else if (e.key === 'PageDown') { e.preventDefault(); moveFocus(shiftMonths(focused, e.shiftKey ? 12 : 1)); }
                else if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    if (!isOutOfRange(focused)) {
                        finish(formatIsoDate(focused.year, focused.month, focused.day));
                    }
                }
            }
        }

        bg.addEventListener('mousedown', function (e) {
            e.preventDefault();
            finish(undefined);
        });
        panel.addEventListener('mousedown', function (e) {
            // Keep focus inside the popup without blurring the host input unless clicking the year input.
            if (!e.target || e.target.tagName !== 'INPUT') {
                e.preventDefault();
            }
        });

        window.addEventListener('keydown', onKeyDown, true);
        window.addEventListener('blur', onDismiss);
        window.addEventListener('resize', onDismiss);
        document.addEventListener('scroll', onDismiss, true);

        render();

        var r = input.getBoundingClientRect();
        panel.style.left = r.left + 'px';
        panel.style.top = (r.bottom + 2) + 'px';
        document.body.appendChild(host);

        requestAnimationFrame(function () {
            var pr = panel.getBoundingClientRect();
            if (pr.bottom > innerHeight && r.top - pr.height - 2 >= 0) {
                panel.style.top = (r.top - pr.height - 2) + 'px';
            } else if (pr.bottom > innerHeight) {
                panel.style.top = Math.max(0, innerHeight - pr.height) + 'px';
            }
            if (pr.right > innerWidth) {
                panel.style.left = Math.max(0, innerWidth - pr.width - 4) + 'px';
            }
        });
    }

    // Intercept programmatic showPicker() on <input type="date">.
    if (typeof HTMLInputElement !== 'undefined' && typeof HTMLInputElement.prototype.showPicker === 'function') {
        var origShowPicker = HTMLInputElement.prototype.showPicker;
        HTMLInputElement.prototype.showPicker = function () {
            if (isDateInput(this)) {
                openPicker(this);
                return;
            }
            return origShowPicker.apply(this, arguments);
        };
    }

    // Capture-phase mousedown: intercept clicks on the calendar icon indicator
    // while leaving the date text segments free for direct keyboard typing.
    document.addEventListener('mousedown', function (e) {
        if (e.button !== 0) return;
        var input = e.target && e.target.closest ? e.target.closest('input[type="date"]') : null;
        if (!isDateInput(input)) return;
        if (!isIndicatorClick(input, e)) return;
        e.preventDefault();
        if (openState && openState.input === input) {
            closeOpen();
            return;
        }
        input.focus();
        openPicker(input);
    }, true);

    // Swallow the click following an indicator mousedown so Chromium does not
    // try to spawn (and immediately dismiss) its broken windowless popup.
    document.addEventListener('click', function (e) {
        if (e.button !== 0) return;
        var input = e.target && e.target.closest ? e.target.closest('input[type="date"]') : null;
        if (!isDateInput(input)) return;
        if (!isIndicatorClick(input, e)) return;
        e.preventDefault();
    }, true);

    document.addEventListener('keydown', function (e) {
        if (openState) return;
        if (!isDateInput(document.activeElement)) return;
        var opens = e.key === 'F4'
            || (e.altKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp'));
        if (!opens) return;
        e.preventDefault();
        openPicker(document.activeElement);
    }, true);

    // Expose pure helpers for unit tests only when a test hook is requested.
    if (typeof window !== 'undefined' && window.__JELLIUM_DATE_PICKER_TEST__) {
        window.__JELLIUM_DATE_PICKER_TEST__ = {
            parseIsoDate: parseIsoDate,
            formatIsoDate: formatIsoDate,
            compareDates: compareDates,
            shiftDays: shiftDays,
            shiftMonths: shiftMonths,
            isDateInput: isDateInput,
            isIndicatorClick: isIndicatorClick,
            openPicker: openPicker,
            closeOpen: closeOpen,
        };
    }
})();
