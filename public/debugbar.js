(() => {
    if (window.__debugbar) return;
    window.__debugbar = true;

    const script = document.currentScript;
    const endpoint = '/_debugbar/requests';
    const settings = {
        editor: script.dataset.editor || 'vscode',
        root: (script.dataset.root || '').replace(/\/$/, ''),
        build: script.dataset.build || 'release',
        slowQueryMs: Number(script.dataset.slowQueryMs || 100),
    };
    const saved = JSON.parse(localStorage.getItem('debugbar') || '{}');
    const state = {
        open: saved.open ?? false,
        tab: saved.tab ?? 'timeline',
        height: saved.height ?? 320,
        kind: saved.kind ?? 'all',
        entry: null,
        baseline: null,
        history: [],
        selectedSpan: null,
    };

    const host = document.createElement('div');
    const root = host.attachShadow({ mode: 'open' });
    document.body.appendChild(host);

    root.innerHTML = `
        <style>
            :host { all: initial; }
            * { box-sizing: border-box; }
            .bar {
                --bg: #18181b; --raised: #27272a; --line: #3f3f46; --text: #e5e7eb; --dim: #a1a1aa; --accent: #f53003;
                --ok: #4ade80; --info: #60a5fa; --warn: #fbbf24; --error: #f87171; --wait: #52525b;
                position: fixed; left: 0; right: 0; bottom: 0; z-index: 2147483647;
                font: 12px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--text); background: var(--bg);
                border-top: 2px solid var(--accent);
            }
            @media (prefers-color-scheme: light) {
                .bar { --bg: #fafafa; --raised: #f0f0f1; --line: #d4d4d8; --text: #18181b; --dim: #71717a;
                    --ok: #15803d; --info: #1d4ed8; --warn: #b45309; --error: #b91c1c; --wait: #d4d4d8; }
            }
            .grip { position: absolute; top: -4px; left: 0; right: 0; height: 6px; cursor: ns-resize; }
            .closed .grip { display: none; }
            .head { display: flex; align-items: center; gap: 2px; height: 32px; padding: 0 8px; overflow: hidden; }
            .logo { font-weight: 700; color: var(--accent); margin-right: 8px; }
            .tabs { display: flex; gap: 2px; overflow-x: auto; scrollbar-width: none; }
            button { font: inherit; color: inherit; background: none; border: 0; padding: 4px 8px; border-radius: 4px; cursor: pointer; white-space: nowrap; }
            button:hover { background: var(--raised); }
            button.active { background: var(--line); }
            .count { margin-left: 4px; padding: 0 5px; border-radius: 8px; background: var(--line); }
            .count.warn { background: var(--warn); color: #18181b; }
            .count.error { background: var(--error); color: #18181b; }
            .spacer { flex: 1; min-width: 8px; }
            .meta { display: flex; gap: 10px; align-items: center; white-space: nowrap; }
            .path { overflow: hidden; text-overflow: ellipsis; max-width: 26vw; }
            .badge { padding: 0 6px; border-radius: 4px; background: var(--warn); color: #18181b; }
            .ok { color: var(--ok); } .redirect { color: var(--info); } .warn { color: var(--warn); } .error { color: var(--error); }
            .panel { overflow: auto; border-top: 1px solid var(--line); }
            .closed .panel { display: none; }
            table { width: 100%; border-collapse: collapse; }
            td { padding: 5px 8px; border-bottom: 1px solid var(--raised); vertical-align: top; }
            td.wide { width: 100%; white-space: pre-wrap; word-break: break-word; }
            td.nowrap { white-space: nowrap; }
            td.right { text-align: right; white-space: nowrap; }
            tr.clickable { cursor: pointer; } tr.clickable:hover, tr.current { background: var(--raised); }
            tr.heading td { color: var(--dim); background: var(--raised); }
            a { color: var(--dim); text-decoration: none; } a:hover { color: var(--text); text-decoration: underline; }
            .dim { color: var(--dim); }
            .empty { padding: 16px; color: var(--dim); }
            .chips { display: flex; gap: 4px; padding: 6px 8px; border-bottom: 1px solid var(--raised); }
            .track { position: relative; height: 14px; min-width: 240px; background: var(--raised); border-radius: 2px; }
            .track i { position: absolute; top: 0; bottom: 0; min-width: 2px; border-radius: 2px; background: var(--wait); }
            .track b { position: absolute; top: 0; bottom: 0; left: 0; border-radius: 2px; }
            td.track-cell { width: 50%; }
            .legend { display: flex; gap: 14px; padding: 6px 8px; color: var(--dim); border-bottom: 1px solid var(--raised); }
            .legend span::before { content: ''; display: inline-block; width: 10px; height: 10px; margin-right: 5px; border-radius: 2px; background: var(--swatch); vertical-align: -1px; }
            pre { margin: 0; font: inherit; white-space: pre-wrap; word-break: break-word; }
        </style>
        <div class="bar">
            <div class="grip"></div>
            <div class="head">
                <span class="logo">Debugbar</span>
                <span class="tabs"></span>
                <span class="spacer"></span>
                <span class="meta"></span>
                <button class="toggle"></button>
            </div>
            <div class="panel"></div>
        </div>`;

    const bar = root.querySelector('.bar');
    const tabs = root.querySelector('.tabs');
    const meta = root.querySelector('.meta');
    const panel = root.querySelector('.panel');
    const toggle = root.querySelector('.toggle');
    const grip = root.querySelector('.grip');

    const el = (tag, className, text) => {
        const node = document.createElement(tag);
        if (className) node.className = className;
        if (text !== undefined) node.textContent = text;
        return node;
    };
    const ms = (value) => `${value.toFixed(value < 10 ? 2 : 0)} ms`;
    const bytes = (value) => (value < 1024 ? `${value} B` : value < 1048576 ? `${(value / 1024).toFixed(1)} KB` : `${(value / 1048576).toFixed(1)} MB`);
    const statusClass = (status) => (status >= 500 ? 'error' : status >= 400 ? 'warn' : status >= 300 ? 'redirect' : 'ok');
    const levelClass = { ERROR: 'error', WARN: 'warn', INFO: 'ok' };
    const spanColors = { db_query: 'var(--info)', cache: 'var(--ok)', redis: 'var(--ok)', http_client: 'var(--warn)', mail: '#c084fc', sms: '#c084fc', job: 'var(--accent)', background: 'var(--accent)' };
    const spanColor = (span) => (span.failed ? 'var(--error)' : (spanColors[span.kind] ?? '#f472b6'));

    const editors = {
        vscode: 'vscode://file/{file}:{line}:{column}',
        cursor: 'cursor://file/{file}:{line}:{column}',
        windsurf: 'windsurf://file/{file}:{line}:{column}',
        zed: 'zed://file/{file}:{line}:{column}',
        sublime: 'subl://open?url=file://{file}&line={line}',
        idea: 'idea://open?file={file}&line={line}',
    };
    const editorUrl = (location) => {
        const match = /^(.*?):(\d+)(?::(\d+))?$/.exec(location);
        if (!match) return null;
        const template = settings.editor.includes('{file}') ? settings.editor : editors[settings.editor];
        if (!template) return null;
        const file = match[1].startsWith('/') ? match[1] : `${settings.root}/${match[1]}`;
        return template.replace('{file}', encodeURI(file)).replace('{line}', match[2]).replace('{column}', match[3] ?? '1');
    };
    const link = (location) => {
        if (!location) return el('span', 'dim', '');
        const url = editorUrl(location);
        const shown = location.replace(/^.*\/registry\/src\/[^/]+\//, '');
        if (!url) return el('span', 'dim', shown);
        const node = el('a', '', shown);
        node.href = url;
        node.title = 'Open in editor';
        node.addEventListener('click', (event) => event.stopPropagation());
        return node;
    };

    const table = (rows, message) => {
        if (!rows.length) return el('div', 'empty', message);
        const node = el('table');
        rows.forEach((row) => node.appendChild(row));
        return node;
    };
    const row = (cells, className) => {
        const node = el('tr', className);
        cells.forEach(([content, cellClass]) => {
            const cell = el('td', cellClass);
            if (content instanceof Node) cell.appendChild(content);
            else cell.textContent = content;
            node.appendChild(cell);
        });
        return node;
    };
    const heading = (text) => row([[text, 'nowrap'], ['', 'wide']], 'heading');
    const pairs = (title, items) => (items.length ? [heading(title), ...items.map(([name, value]) => row([[name, 'nowrap'], [value, 'wide']]))] : []);
    const fieldsText = (fields) => Object.entries(fields).map(([key, value]) => `${key}=${typeof value === 'string' ? value : JSON.stringify(value)}`).join('  ');
    const stack = (...nodes) => {
        const node = el('div');
        nodes.filter(Boolean).forEach((child) => node.appendChild(child));
        return node;
    };

    const spansOf = (entry, kinds) => entry.spans.filter((span) => kinds.includes(span.kind));

    const timeline = (entry) => {
        const children = new Map();
        const known = new Set(entry.spans.map((span) => span.id));
        entry.spans.forEach((span) => {
            const parent = known.has(span.parent) ? span.parent : null;
            children.set(parent, [...(children.get(parent) ?? []), span]);
        });
        const ordered = [];
        const walk = (parent, depth) =>
            (children.get(parent) ?? []).sort((a, b) => a.start_ms - b.start_ms).forEach((span) => {
                ordered.push([span, depth]);
                walk(span.id, depth + 1);
            });
        walk(null, 0);

        const total = Math.max(entry.duration_ms, ...entry.spans.map((span) => span.start_ms + span.duration_ms), 0.001);
        const track = (start, duration, busy, color) => {
            const node = el('div', 'track');
            const waiting = el('i');
            waiting.style.left = `${(start / total) * 100}%`;
            waiting.style.width = `${(duration / total) * 100}%`;
            const working = el('b');
            working.style.width = `${duration > 0 ? Math.min(100, (busy / duration) * 100) : 100}%`;
            working.style.background = color;
            waiting.appendChild(working);
            node.appendChild(waiting);
            return node;
        };

        const legend = el('div', 'legend');
        [['On the thread', 'var(--accent)'], ['Waiting', 'var(--wait)'], ['Query', 'var(--info)'], ['Cache', 'var(--ok)'], ['HTTP', 'var(--warn)'], ['Your spans', '#f472b6']].forEach(([label, color]) => {
            const item = el('span', '', label);
            item.style.setProperty('--swatch', color);
            legend.appendChild(item);
        });

        const busy = entry.profile?.busy_ms ?? entry.duration_ms;
        const rows = [
            row([
                [`${entry.method} ${entry.path}`, 'nowrap'],
                [track(0, entry.duration_ms, busy, 'var(--accent)'), 'track-cell'],
                [`${ms(busy)} busy`, 'right dim'],
                [ms(entry.duration_ms), 'right'],
            ]),
        ];
        ordered.forEach(([span, depth]) => {
            const label = el('span', span.failed ? 'error' : '', `${'  '.repeat(depth + 1)}${span.name}`);
            label.style.whiteSpace = 'pre';
            const node = row(
                [
                    [label, 'nowrap'],
                    [track(span.start_ms, span.duration_ms, span.busy_ms, spanColor(span)), 'track-cell'],
                    [`${ms(span.busy_ms)} busy`, 'right dim'],
                    [ms(span.duration_ms), 'right'],
                ],
                state.selectedSpan === span.id ? 'clickable current' : 'clickable',
            );
            node.addEventListener('click', () => {
                state.selectedSpan = state.selectedSpan === span.id ? null : span.id;
                render();
            });
            rows.push(node);
            if (state.selectedSpan === span.id) {
                const detail = stack(el('pre', '', [span.kind, span.target, fieldsText(span.fields)].filter(Boolean).join('  ')), link(span.location));
                const cell = el('td', 'wide');
                cell.colSpan = 4;
                cell.appendChild(detail);
                const detailRow = el('tr', 'current');
                detailRow.appendChild(cell);
                rows.push(detailRow);
            }
        });

        const hint = entry.spans.length ? null : el('div', 'empty', 'No spans. Spans appear once the application logs through its tracing subscriber, which `Application::run` sets up.');
        return stack(legend, table(rows, ''), hint);
    };

    const queries = (entry) => {
        const repeats = new Map();
        entry.queries.forEach((query) => {
            const key = `${query.location}\n${query.sql}`;
            repeats.set(key, (repeats.get(key) ?? 0) + 1);
        });
        return table(
            entry.queries.map((query) => {
                const times = repeats.get(`${query.location}\n${query.sql}`);
                const sql = stack(el('pre', '', query.bindings.length ? `${query.sql}\n[${query.bindings.join(', ')}]` : query.sql));
                if (times > 1) sql.appendChild(el('span', times >= 5 ? 'warn' : 'dim', `ran ${times} times from this place`));
                const copy = el('button', 'dim', 'Copy');
                copy.addEventListener('click', () => navigator.clipboard?.writeText(query.sql));
                return row([
                    [sql, 'wide'],
                    [[query.connection, query.in_transaction ? 'tx' : null, query.read ? null : 'write'].filter(Boolean).join(' · '), 'nowrap dim'],
                    [link(query.location), 'nowrap'],
                    [ms(query.duration_ms), `right ${query.duration_ms >= settings.slowQueryMs ? 'warn' : ''}`],
                    [copy, 'nowrap'],
                ]);
            }),
            'No queries.',
        );
    };

    const operations = (kinds, describe, message) => (entry) =>
        table(
            spansOf(entry, kinds).map((span) =>
                row([
                    [span.name, `nowrap ${span.failed ? 'error' : ''}`],
                    [describe(span), 'wide'],
                    [link(span.location), 'nowrap'],
                    [ms(span.duration_ms), 'right'],
                ]),
            ),
            message,
        );
    const without = (fields, ...names) => Object.fromEntries(Object.entries(fields).filter(([name]) => !names.includes(name)));

    const panels = {
        timeline,
        insights: (entry) =>
            table(
                entry.insights.map((insight) =>
                    row([
                        [insight.kind.replaceAll('_', ' '), `nowrap ${insight.severity === 'warning' ? 'warn' : 'dim'}`],
                        [insight.message, 'wide'],
                        [link(insight.location), 'nowrap'],
                    ]),
                ),
                'Nothing stands out.',
            ),
        queries,
        logs: (entry) =>
            table(
                entry.logs.map((log) =>
                    row([
                        [log.level, `nowrap ${levelClass[log.level] ?? 'dim'}`],
                        [[log.message, fieldsText(log.fields)].filter(Boolean).join('  '), 'wide'],
                        [link(log.location), 'nowrap'],
                        [`+${ms(log.at_ms)}`, 'right dim'],
                    ]),
                ),
                'No log lines.',
            ),
        messages: (entry) =>
            table(
                entry.messages.map((message) =>
                    row([
                        [message.label, 'nowrap'],
                        [el('pre', '', message.value), 'wide'],
                        [message.type_name ?? '', 'nowrap dim'],
                        [link(message.location), 'nowrap'],
                    ]),
                ),
                'No messages. Send one with `debugbar::dump!(value)`.',
            ),
        errors: (entry) =>
            table(
                entry.exceptions.map((exception) =>
                    row([
                        [String(exception.status), 'nowrap error'],
                        [el('pre', '', exception.chain.length > 1 ? exception.chain.map((cause, index) => `${'  '.repeat(index)}${index ? '↳ ' : ''}${cause}`).join('\n') : exception.message), 'wide'],
                        [link(exception.location), 'nowrap'],
                    ]),
                ),
                'No errors.',
            ),
        cache: operations(['cache', 'redis'], (span) => {
            const hit = span.fields['cache.hit'];
            return [span.fields['cache.key'], hit === undefined ? null : hit ? 'hit' : 'miss', span.fields['cache.store']].filter((part) => part !== null && part !== undefined).join('  ·  ');
        }, 'No cache or Redis operations.'),
        http: operations(['http_client'], (span) => `${span.fields.status ?? ''}  ${span.fields.url ?? ''}`.trim(), 'No outgoing requests.'),
        mail: operations(['mail', 'sms'], (span) => fieldsText(without(span.fields, 'mail.message.id')), 'No mail.'),
        inertia: (entry) =>
            table(
                [
                    ...pairs('Page', [['component', entry.inertia.component], ['url', entry.inertia.url], ['version', entry.inertia.version ?? '']]),
                    heading(`Props · ${bytes(entry.inertia.props.reduce((total, prop) => total + prop.bytes, 0))}`),
                    ...entry.inertia.props.map((prop) => row([[prop.name, 'nowrap'], [`${prop.kind}  ·  ${bytes(prop.bytes)}`, 'wide']])),
                ],
                '',
            ),
        request: (entry) =>
            table(
                [
                    ...pairs('Route', entry.route ? [['uri', entry.route.uri], ['handler', entry.route.handler], ...entry.route.params] : []),
                    ...pairs('Session', Object.entries(entry.session ?? {}).map(([name, value]) => [name, typeof value === 'string' ? value : JSON.stringify(value)])),
                    ...pairs(entry.kind === 'request' ? 'Request headers' : 'Details', entry.request_headers),
                    ...pairs('Response headers', entry.response_headers),
                ],
                'Nothing recorded.',
            ),
        compare: (entry) => {
            const base = state.baseline;
            const measures = [
                ['Duration', (item) => item.duration_ms, ms],
                ['On the thread', (item) => item.profile?.busy_ms ?? 0, ms],
                ['Longest poll', (item) => item.profile?.longest_poll_ms ?? 0, ms],
                ['Queries', (item) => item.queries.length, String],
                ['Time in queries', (item) => item.queries.reduce((total, query) => total + query.duration_ms, 0), ms],
                ['Spans', (item) => item.spans.length, String],
                ['Allocations', (item) => item.profile?.allocations?.count ?? 0, String],
                ['Allocated', (item) => item.profile?.allocations?.bytes ?? 0, bytes],
                ['Log lines', (item) => item.logs.length, String],
                ['Insights', (item) => item.insights.length, String],
            ];
            return table(
                [
                    row([['', 'nowrap'], [`${base.method} ${base.path}`, 'nowrap dim'], [`${entry.method} ${entry.path}`, 'nowrap dim'], ['Change', 'wide dim']], 'heading'),
                    ...measures.map(([label, read, format]) => {
                        const [before, after] = [read(base), read(entry)];
                        const change = after - before;
                        const percent = before ? ` (${change > 0 ? '+' : ''}${((change / before) * 100).toFixed(0)}%)` : '';
                        return row([
                            [label, 'nowrap'],
                            [format(before), 'nowrap'],
                            [format(after), 'nowrap'],
                            [change === 0 ? 'same' : `${change > 0 ? '+' : '−'}${format(Math.abs(change))}${percent}`, `wide ${change > 0 ? 'warn' : change < 0 ? 'ok' : 'dim'}`],
                        ]);
                    }),
                ],
                '',
            );
        },
        history: (entry) => {
            const chips = el('div', 'chips');
            ['all', 'request', 'job', 'command', 'scheduled_task'].forEach((kind) => {
                const chip = el('button', state.kind === kind ? 'active' : '', kind.replace('_', ' '));
                chip.addEventListener('click', () => {
                    state.kind = kind;
                    render();
                });
                chips.appendChild(chip);
            });
            const rows = state.history
                .filter((item) => state.kind === 'all' || item.kind === state.kind)
                .map((item) => {
                    const pin = el('button', state.baseline?.id === item.id ? 'active' : 'dim', state.baseline?.id === item.id ? 'Baseline' : 'Compare');
                    pin.addEventListener('click', async (event) => {
                        event.stopPropagation();
                        state.baseline = state.baseline?.id === item.id ? null : await json(`${endpoint}/${item.id}`);
                        render();
                    });
                    const node = row(
                        [
                            [item.method, 'nowrap'],
                            [String(item.status), `nowrap ${statusClass(item.status)}`],
                            [item.path, 'wide'],
                            [item.insights + item.exceptions ? `${item.insights + item.exceptions} to look at` : '', 'nowrap warn'],
                            [`${item.queries} queries`, 'nowrap dim'],
                            [ms(item.duration_ms), 'right'],
                            [new Date(item.started_at).toLocaleTimeString(), 'nowrap dim'],
                            [pin, 'nowrap'],
                        ],
                        item.id === entry.id ? 'clickable current' : 'clickable',
                    );
                    node.addEventListener('click', () => show(item.id));
                    return node;
                });
            return stack(chips, table(rows, 'Nothing recorded.'));
        },
    };

    const visibleTabs = (entry) =>
        Object.keys(panels).filter((name) => {
            if (name === 'messages') return entry.messages.length;
            if (name === 'errors') return entry.exceptions.length;
            if (name === 'insights') return entry.insights.length;
            if (name === 'cache') return spansOf(entry, ['cache', 'redis']).length;
            if (name === 'http') return spansOf(entry, ['http_client']).length;
            if (name === 'mail') return spansOf(entry, ['mail', 'sms']).length;
            if (name === 'inertia') return entry.inertia;
            if (name === 'compare') return state.baseline && state.baseline.id !== entry.id;
            return true;
        });

    const render = () => {
        const entry = state.entry;
        bar.classList.toggle('closed', !state.open);
        panel.style.height = `${state.height}px`;
        toggle.textContent = state.open ? '▼' : '▲';
        localStorage.setItem('debugbar', JSON.stringify({ open: state.open, tab: state.tab, height: state.height, kind: state.kind }));
        if (!entry) return;

        const names = visibleTabs(entry);
        const tab = names.includes(state.tab) ? state.tab : 'timeline';
        const counts = {
            insights: entry.insights.length,
            queries: entry.queries.length,
            logs: entry.logs.length,
            messages: entry.messages.length,
            errors: entry.exceptions.length,
            cache: spansOf(entry, ['cache', 'redis']).length,
            http: spansOf(entry, ['http_client']).length,
            mail: spansOf(entry, ['mail', 'sms']).length,
        };
        const alarming = { insights: entry.insights.some((insight) => insight.severity === 'warning') ? 'warn' : '', errors: 'error' };
        tabs.replaceChildren(
            ...names.map((name) => {
                const button = el('button', state.open && tab === name ? 'active' : '', name[0].toUpperCase() + name.slice(1));
                if (counts[name] !== undefined) button.appendChild(el('span', `count ${alarming[name] ?? ''}`, String(counts[name])));
                button.addEventListener('click', () => {
                    state.open = !(state.open && tab === name);
                    state.tab = name;
                    render();
                });
                return button;
            }),
        );

        const queryTime = entry.queries.reduce((total, query) => total + query.duration_ms, 0);
        const allocations = entry.profile?.allocations;
        const facts = [
            el('span', '', entry.method),
            el('span', 'path', entry.path),
            el('span', statusClass(entry.status), String(entry.status)),
            el('span', '', ms(entry.duration_ms)),
        ];
        if (entry.profile) facts.push(el('span', 'dim', `CPU ${ms(entry.profile.busy_ms)}`));
        facts.push(el('span', 'dim', `DB ${ms(queryTime)}`));
        if (allocations) facts.push(el('span', 'dim', `${allocations.count.toLocaleString()} allocs · ${bytes(allocations.bytes)}`));
        if (settings.build === 'debug') {
            const badge = el('span', 'badge', 'debug build');
            badge.title = 'Timings of a debug build run several times slower than a release build.';
            facts.push(badge);
        }
        facts.forEach((fact) => (fact.title ||= fact.textContent));
        meta.replaceChildren(...facts);
        panel.replaceChildren(panels[tab](entry));
    };

    const nativeFetch = window.fetch.bind(window);
    const json = (url) => nativeFetch(url, { headers: { accept: 'application/json' } }).then((response) => (response.ok ? response.json() : null));

    async function show(id) {
        const [entry, history] = await Promise.all([json(`${endpoint}/${id}`), json(endpoint)]);
        if (!entry) return;
        state.entry = entry;
        state.history = history ?? [];
        state.selectedSpan = null;
        render();
    }

    // Inertia visits and other background requests update the bar through their response header...
    window.fetch = async (...args) => {
        const response = await nativeFetch(...args);
        const id = response.headers.get('x-debugbar-id');
        if (id) show(id);
        return response;
    };

    const nativeSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.send = function (...args) {
        this.addEventListener('loadend', () => {
            const id = this.getAllResponseHeaders().toLowerCase().includes('x-debugbar-id') && this.getResponseHeader('x-debugbar-id');
            if (id) show(id);
        });
        return nativeSend.apply(this, args);
    };

    toggle.addEventListener('click', () => {
        state.open = !state.open;
        render();
    });

    grip.addEventListener('pointerdown', (event) => {
        grip.setPointerCapture(event.pointerId);
        const resize = (move) => {
            state.height = Math.max(120, Math.min(window.innerHeight - 80, window.innerHeight - move.clientY - 32));
            panel.style.height = `${state.height}px`;
        };
        grip.addEventListener('pointermove', resize);
        grip.addEventListener('pointerup', () => {
            grip.removeEventListener('pointermove', resize);
            render();
        }, { once: true });
    });

    render();
    show(script.dataset.request);
})();
