'use strict';

const $ = id => document.getElementById(id);
const text = value => typeof value === 'string' && value.trim() !== '';
const timestamp = value => Number.isFinite(value) && value > 0 && value <= 8640000000000;
const browserLanguage = () => navigator.language.toLowerCase().startsWith('zh') ? 'zh' : 'en';
let language = browserLanguage();
try {
  const saved = localStorage.getItem('hybridscale.language');
  if (['en', 'zh'].includes(saved)) language = saved;
} catch { /* Storage is optional. */ }
const t = (en, zh) => language === 'zh' ? zh : en;
const missing = () => t('Not collected', '未采集');
const show = value => text(value) ? value : missing();
const versionLabel = report => report ? show(report.version) : t('Awaiting report', '等待上报');
const modeLabel = mode => mode === 'apply' ? t('Apply', '自动应用')
  : mode === 'audit' ? t('Audit', '仅审计') : show(mode);
function transport(kind) {
  switch (kind) {
    case 'direct': return t('Direct', '直连');
    case 'peer_relay': return t('Peer relay', '节点中继');
    case 'relay': return t('Relay', '中继');
    default: return show(kind);
  }
}
const date = value => timestamp(value)
  ? new Date(value * 1000).toLocaleString(t('en-GB', 'zh-CN'), {hour12: false})
  : missing();

let data, selected, direction, updated, error, loading = false;
let target = '', assignments = new Map(), storageFailed = false;
const pages = ['hosts', 'paths', 'upgrades'];
const page = () => pages.includes(location.hash.slice(1)) ? location.hash.slice(1) : 'hosts';

// All report fields, including the restore transaction, are plain text.
function el(tag, cls, ...children) {
  const element = document.createElement(tag);
  if (cls) element.className = cls;
  for (const item of children) {
    if (item != null) element.append(item instanceof Node ? item : String(item));
  }
  return element;
}
const div = (cls, ...items) => el('div', cls, ...items);
const muted = value => el('p', 'muted', value);
const badge = (value, tone = 'neutral') => el('span', `tag ${tone}`, value);
const empty = value => div('empty', value);
const fact = (key, value) => div('', el('dt', '', key), el('dd', '', value));
const section = (title, ...items) => div('section', el('h3', '', title), ...items);
const cell = (...items) => el('td', '', ...items);
const mono = value => div('mono', show(value));
const small = value => el('small', '', value);
function button(label, cls, click) {
  const b = el('button', cls, label);
  b.type = 'button';
  b.addEventListener('click', click);
  return b;
}
function table(labels, rows, cls = '') {
  const header = el('tr');
  labels.forEach(label => header.append(el('th', '', label)));
  const body = el('tbody');
  rows.forEach(row => body.append(row));
  return div('scroll', el('table', cls, el('thead', '', header), body));
}

function ruleState(node) {
  const plan = node.report?.plan;
  const r = plan?.report;
  if (!r || r.node !== node.name || !Array.isArray(r.findings)) return [missing()];
  if (r.findings.some(f => f?.level === 'drift')) return [t('Drift', '有偏差'), 'warn'];
  if (r.findings.length) return [t('Incomplete', '观测不全'), 'warn'];
  if (text(plan.transaction)) return [t('Changes planned', '有变更'), 'warn'];
  if (plan.transaction !== null || !Number.isInteger(r.peers) || r.peers < 0) return [missing()];
  return [t('No findings', '无异常项'), reportWarning(node.report) ? 'neutral' : 'good'];
}

function expirationBadge() {
  const tag = badge(t('Snapshot expired', '快照已过期'), 'warn');
  tag.classList.add('expiry');
  tag.hidden = !timestamp(data.expires_at) || Date.now() < data.expires_at * 1000;
  return tag;
}

function snapshot(report) {
  const at = report?.snapshot_at;
  if (!timestamp(at) || !timestamp(data.issued_at)) return badge(missing());
  if (at < data.issued_at) return badge(t('Behind', '快照落后'), 'warn');
  if (at > data.issued_at) return badge(t('Newer', '快照较新'));
  return div('', badge(t('In sync', '快照一致'), 'neutral'), expirationBadge());
}

const relativeFormats = {
  en: new Intl.RelativeTimeFormat('en', {style: 'short'}),
  zh: new Intl.RelativeTimeFormat('zh-CN', {style: 'short'}),
};
function age(at) {
  if (!timestamp(at)) return missing();
  const seconds = Date.now() / 1000 - at;
  if (seconds < 0) return t('Future timestamp', '时间晚于本机');
  const [scale, unit] = seconds >= 86400 ? [86400, 'day'] : seconds >= 3600 ? [3600, 'hour']
    : seconds >= 60 ? [60, 'minute'] : [1, 'second'];
  return relativeFormats[language].format(-Math.floor(seconds / scale), unit);
}

function relative(at) {
  if (!timestamp(at)) return missing();
  const clock = el('time', '', age(at));
  clock.dateTime = new Date(at * 1000).toISOString();
  clock.title = date(at);
  return clock;
}

function reportWarning(report) {
  if (!timestamp(report?.received_at)) return t('Report time unknown', '报告时间未知');
  if (timestamp(data.issued_at) && report.received_at < data.issued_at)
    return t('Old report · before publication', '旧报告 · 早于本次发布');
  if (timestamp(data.issued_at) && timestamp(report.snapshot_at) && report.snapshot_at < data.issued_at)
    return t('Older snapshot', '快照落后');
  return '';
}

function reportTime(report) {
  const at = report?.received_at;
  if (!timestamp(at)) return missing();
  const warning = reportWarning(report);
  return div('', date(at), small(relative(at)), warning ? badge(warning, 'warn') : null);
}

function applyResult(report) {
  if (report?.last_apply_ok === false) return badge(t('Failed', '失败'), 'bad');
  if (report?.last_apply_ok === true) return badge(t('Succeeded', '成功'), 'good');
  return badge(missing());
}

function overview() {
  const reports = data.nodes.filter(n => timestamp(n.report?.received_at));
  const versions = new Set(data.nodes.map(n => n.report?.version).filter(text));
  const metric = (label, value) => div('metric', muted(label), el('strong', '', value));
  const expires = data.expires_at;
  $('overview').replaceChildren(
    div('metrics',
      metric(t('Hosts', '主机数量'), data.nodes.length),
      metric(t('Reports received', '已收到报告'), `${reports.length} / ${data.nodes.length}`),
      metric(t('Host versions', '主机版本'), [...versions].join(', ') || versionLabel()),
      metric(t('Console version', '控制台版本'), show(data.version))),
    div('snapshot',
      el('span', '', t('Published · ', '拓扑发布 · '), date(data.issued_at)),
      el('span', '', t('Expires · ', '到期 · '), date(expires)),
      expirationBadge()));
}

function details(node) {
  const report = node.report;
  const plan = report?.plan;
  const r = plan?.report;
  const panel = el('aside', 'panel pad stack',
    div('row', el('h2', '', node.name), badge(...ruleState(node))),
    el('dl', 'facts',
      fact(t('Tailnet IP', 'Tailnet 地址'), mono(node.tailnet_ip)),
      fact(t('Pod subnet', 'Pod 网段'), mono(node.pod_cidr)),
      fact(t('Version', '版本'), versionLabel(report)),
      fact(t('Mode', '运行模式'), modeLabel(report?.mode)),
      fact(t('Report received', '报告接收时间'), reportTime(report)),
      fact(t('Synced snapshot', '已同步快照时间'), date(report?.snapshot_at)),
      fact(t('Last apply', '上次应用时间'), date(report?.last_apply_at)),
      fact(t('Apply result', '应用结果'), applyResult(report))));
  if (!report) {
    panel.append(muted(t('No host report received.', '尚未收到这台主机的报告。')));
    return panel;
  }
  if (r?.node !== node.name) {
    panel.append(muted(r ? t('Plan node does not match the host.', '计划中的节点名与主机不符。') : missing()));
    return panel;
  }
  const findings = section(t('Audit findings', '审计结果'),
    muted(`${t('Peers', '对端数')} · ${Number.isInteger(r.peers) && r.peers >= 0 ? r.peers : missing()}`));
  if (!Array.isArray(r.findings)) findings.append(muted(missing()));
  else if (!r.findings.length) findings.append(muted(t('No findings in this report.', '这份报告没有异常项。')));
  else for (const f of r.findings) {
    findings.append(div('finding', el('strong', '', show(f?.check), ' · ', show(f?.level)),
      el('p', '', show(f?.message))));
  }
  const transaction = text(plan.transaction) ? el('pre', '', plan.transaction)
    : muted(plan.transaction === null ? t('No transaction generated.', '未生成变更事务。') : missing());
  panel.append(findings, section(t('Planned transaction', '计划变更事务'), transaction));
  return panel;
}

let query = '';
function hostsView() {
  const search = el('input');
  search.type = 'search';
  search.placeholder = t('Host, IP or subnet', '主机、IP 或网段');
  search.setAttribute('aria-label', search.placeholder);
  search.value = query;
  const list = div('');
  const panel = div('');
  panel.setAttribute('aria-live', 'polite');
  const rows = [];
  function choose(node, scroll = false) {
    selected = node.name;
    for (const [host, row, name] of rows) {
      row.classList.toggle('selected', host === node);
      name.setAttribute('aria-pressed', String(host === node));
    }
    panel.replaceChildren(details(node));
    if (scroll && matchMedia('(max-width: 70rem)').matches) panel.scrollIntoView({block:'nearest'});
  }
  for (const n of data.nodes) {
    const name = button(n.name, 'link', () => choose(n, true));
    const report = n.report;
    const row = el('tr', 'selectable',
      cell(name, small(modeLabel(report?.mode)), report ? small(relative(report.received_at)) : null),
      cell(mono(n.tailnet_ip), mono(n.pod_cidr)),
      cell(versionLabel(report)),
      cell(snapshot(report), small(date(report?.snapshot_at))),
      cell(badge(...ruleState(n)), report && reportWarning(report) ? small(reportWarning(report)) : null,
        report?.last_apply_ok === false
        ? small(t('Last apply failed', '上次应用失败')) : null));
    row.addEventListener('click', e => { if (!name.contains(e.target)) choose(n, true); });
    rows.push([n, row, name]);
  }
  const noMatch = empty(t('No matching hosts', '没有匹配的主机'));
  list.append(table([t('Host / Mode', '主机 / 模式'), t('Tailnet / Pod CIDR', 'Tailnet / Pod 网段'),
    t('Version', '版本'), t('Synced snapshot', '已同步快照'), t('Last audit', '上次审计')],
  rows.map(item => item[1])), noMatch);
  function filter() {
    query = search.value;
    const term = query.trim().toLowerCase();
    const visible = [];
    for (const [n, row] of rows) {
      row.hidden = ![n.name, n.tailnet_ip, n.pod_cidr].some(v => text(v) && v.toLowerCase().includes(term));
      if (!row.hidden) visible.push(n);
    }
    noMatch.hidden = visible.length > 0;
    panel.hidden = !visible.length;
    if (visible.length) choose(visible.find(n => n.name === selected) || visible[0]);
  }
  search.addEventListener('input', filter);
  filter();
  return div('split', div('panel',
    div('toolbar', el('h2', '', t('Host topology', '主机拓扑')), search),
    muted(t('Report ages refer to receipt time. Snapshot dates refer to publication, not the time sync ran.',
      '主机名下方显示上次收到报告的时间。快照时间取自拓扑发布时间。')), list), panel);
}

function pathsView() {
  const latest = new Map();
  const key = (from, to) => JSON.stringify([from, to]);
  for (const p of data.paths || []) {
    if (!text(p?.from) || !text(p?.to)) continue;
    const id = key(p.from, p.to);
    const prior = latest.get(id);
    if (!prior || !timestamp(prior.at) || (timestamp(p.at) && p.at >= prior.at)) latest.set(id, p);
  }
  const names = data.nodes.map(n => n.name);
  const panel = div('panel pad stack');
  const rows = [];
  let active;
  let initial;
  for (const from of names) {
    const row = el('tr', '', el('th', '', from));
    for (const to of names) {
      if (from === to) {
        row.append(cell(el('span', 'muted', t('Local', '本机'))));
        continue;
      }
      const id = key(from, to);
      const p = latest.get(id);
      const metric = (v, unit) => Number.isFinite(v) && v >= 0 ? `${v}${unit}` : missing();
      const latency = metric(p?.latency_ms, ' ms');
      const loss = metric(p?.loss_pct <= 100 ? p.loss_pct : null, '%');
      const online = p?.online === true ? t('Online', '在线') : p?.online === false ? t('Offline', '离线') : missing();
      const state = p?.reachable === true ? t('Reachable', '可达')
        : p?.reachable === false ? t('Unreachable', '不可达') : missing();
      const tone = p?.reachable === false || p?.online === false ? 'bad'
        : p?.loss_pct > 0 ? 'warn' : p?.reachable === true ? 'good' : 'neutral';
      function choose() {
        active?.setAttribute('aria-pressed', 'false');
        direction = id;
        active = b;
        b.setAttribute('aria-pressed', 'true');
        panel.replaceChildren(el('h2', '', t(`${from} to ${to}`, `${from} 至 ${to}`)), el('dl', 'path-details',
          fact(t('Tailnet presence', 'Tailnet 在线状态'), online),
          fact(t('Reachability', '探测可达性'), state), fact('RTT', latency),
          fact(t('Packet loss', '丢包率'), loss), fact(t('Transport', '传输方式'), transport(p?.transport)),
          fact(t('Measured at', '采集时间'), div('', date(p?.at), timestamp(p?.at) ? small(relative(p.at)) : null))));
      }
      const b = button(p ? `${latency} · ${loss}` : missing(), tone, choose);
      if (p) b.append(el('span', '', `${online} · ${transport(p.transport)}`), el('span', '', relative(p.at)));
      b.setAttribute('aria-label', `${t(`${from} to ${to}`, `${from} 至 ${to}`)}: RTT ${latency}, ${t('loss', '丢包')} ${loss}, ${online}, ${transport(p?.transport)}, ${state}, ${date(p?.at)}`);
      b.setAttribute('aria-pressed', 'false');
      if (!initial || id === direction || (!initial.measured && initial.id !== direction && p)) {
        initial = {id, measured: Boolean(p), choose};
      }
      row.append(cell(b));
    }
    rows.push(row);
  }
  initial?.choose();
  const intro = div('pad stack', el('h2', '', t('Tailnet path matrix', 'Tailnet 路径矩阵')),
    muted(t('Rows are sources and columns are destinations. Select a cell for path details.',
      '每行是源主机，每列是目标主机。选择单元格查看路径详情。')));
  return div('stack', initial ? panel : null, div('panel', intro,
    initial ? table([t('Source', '源主机'), ...names], rows, 'matrix')
      : empty(t('At least two hosts are needed for a path.', '至少需要两台主机才能显示路径。'))));
}

// Only operator choices persist. Every version and timestamp comes from the latest GET.
const planKey = () => `hybridscale.plan.${data.cluster}`;
function loadPlan() {
  target = '';
  assignments = new Map();
  storageFailed = false;
  try {
    const saved = JSON.parse(localStorage.getItem(planKey()));
    if (text(saved?.target)) target = saved.target;
    for (const pair of saved?.assignments || []) {
      if (Array.isArray(pair) && text(pair[0]) && text(pair[1])) assignments.set(pair[0], pair[1]);
    }
  } catch { storageFailed = true; }
}

function savePlan() {
  try {
    localStorage.setItem(planKey(), JSON.stringify({target, assignments: [...assignments]}));
    storageFailed = false;
  } catch { storageFailed = true; }
}

function downloadPlan(batches) {
  const manifest = {
    cluster: data.cluster, target_version: target.trim(), snapshot_at: data.issued_at ?? null,
    status_fetched_at: updated, exported_at: Math.floor(Date.now() / 1000),
    batches: Array.from(batches, ([batch, nodes]) => ({batch, nodes})),
  };
  const blob = new Blob([JSON.stringify(manifest, null, 2) + '\n'], {type:'application/json'});
  const url = URL.createObjectURL(blob);
  const a = el('a');
  a.href = url;
  a.download = 'hybridscale-upgrade.json';
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

function progressCard(label, entries) {
  const done = entries.filter(item => item.matches_target === true).length;
  const unknown = entries.filter(item => item.matches_target === null).length;
  const bar = el('progress');
  bar.max = entries.length;
  bar.value = done;
  bar.setAttribute('aria-label', label);
  return div('panel pad', div('row', el('strong', '', label), `${done} / ${entries.length}`),
    bar, small(t(`Reported target · ${unknown} unconfirmed`, `已报告目标版本 · ${unknown} 台未确认`)));
}

function upgradesView() {
  const hosts = new Map(data.nodes.map(n => [n.name, n]));
  const names = new Set([...hosts.keys(), ...assignments.keys()]);
  const version = el('input');
  version.value = target;
  version.placeholder = t('e.g. 1.0.1', '例如 1.0.1');
  version.spellcheck = false;
  const notice = muted('');
  notice.setAttribute('role', 'status');
  const cards = div('batches');
  const batches = new Map();
  const download = button(t('Download JSON', '下载 JSON 清单'), 'primary', () => {
    update(false);
    downloadPlan(batches);
  });
  const inputs = new Map();
  const rows = [];
  const normalize = value => value.trim().replace(/^v(?=\d)/, '');
  function update(save = true) {
    if (save) savePlan();
    batches.clear();
    const entries = [];
    for (const [name, {status}] of inputs) {
      const batch = assignments.get(name);
      const host = hosts.get(name);
      const report = host?.report;
      const known = text(report?.version) && timestamp(report?.received_at)
        && report.received_at >= data.issued_at && Date.now() < data.expires_at * 1000;
      const matches = known && text(target) ? normalize(report.version) === normalize(target) : null;
      status.replaceChildren(!batch ? badge(t('Not scheduled', '未安排'))
        : !host ? badge(t('Not in topology', '不在拓扑中'), 'warn')
        : !text(target) ? badge(t('No target', '目标未设置'))
        : matches == null ? badge(t('Unconfirmed', '未确认'))
        : matches ? badge(t('Version matches', '版本匹配'), 'good') : badge(t('Pending', '待升级'), 'warn'));
      if (!batch) continue;
      const entry = {
        name, in_topology: Boolean(host), reported_version: text(report?.version) ? report.version : null,
        received_at: timestamp(report?.received_at) ? report.received_at : null, matches_target: matches,
      };
      if (!batches.has(batch)) batches.set(batch, []);
      batches.get(batch).push(entry);
      entries.push(entry);
    }
    const ordered = [...batches].sort(([a], [b]) => a.localeCompare(b, 'en', {numeric:true}));
    batches.clear();
    cards.replaceChildren();
    if (entries.length) cards.append(progressCard(t('All batches', '全部批次'), entries));
    for (const [batch, group] of ordered) {
      batches.set(batch, group);
      cards.append(progressCard(`${t('Batch', '批次')} ${batch}`, group));
    }
    download.disabled = !entries.length || !text(target);
    notice.textContent = storageFailed
      ? t('Browser storage unavailable. Download the plan before leaving.', '浏览器无法保存计划，请在离开前下载。')
      : t('Plan stored in this browser for this cluster. No host commands are run.',
        '计划仅保存在此浏览器中，按集群区分。此页面不执行主机命令。');
  }
  for (const name of names) {
    const report = hosts.get(name)?.report;
    const input = el('input');
    input.placeholder = t('Unassigned', '未分批');
    input.setAttribute('aria-label', `${name} · ${t('Batch', '批次')}`);
    input.value = assignments.get(name) || '';
    input.size = 12;
    const status = cell();
    inputs.set(name, {input, status});
    input.addEventListener('input', () => {
      const batch = input.value.trim();
      if (batch) assignments.set(name, batch);
      else assignments.delete(name);
      update();
    });
    rows.push(el('tr', '', cell(el('strong', '', name)), cell(hosts.has(name) ? versionLabel(report) : missing()),
      cell(reportTime(report)), cell(input), status));
  }
  version.addEventListener('input', () => { target = version.value; update(); });
  const assign = button(t('Batch unassigned hosts', '为未分批主机分组'), '', () => {
    const used = new Set(assignments.values());
    let number = 1;
    for (const [name, {input}] of inputs) {
      if (assignments.has(name) || !hosts.has(name)) continue;
      while (used.has(String(number))) number++;
      input.value = String(number++);
      assignments.set(name, input.value);
    }
    update();
  });
  update(false);
  return div('stack',
    div('panel pad stack', el('h2', '', t('Upgrade plan', '版本升级计划')),
      muted(t('Enter a target version and batch names. Automatic grouping places one host per batch. Use the same name to group hosts or clear it to exclude a host.',
        '填写目标版本和批次名。自动分组为每台主机单独安排一批；相同批次名表示同批，留空则不纳入清单。')),
      div('actions controls', el('label', '', t('Target version', '目标版本'), version), assign, download),
      notice),
    cards,
    div('panel', div('pad stack', el('h2', '', t('Reported versions', '主机上报版本')),
      muted(t('Progress uses reports received since the latest valid publication. Refresh after each batch.',
        '进度只统计本次有效拓扑发布后收到的报告。每批升级后刷新核对。'))),
    table([t('Host', '主机'), t('Version', '版本'), t('Report received', '报告接收时间'),
      t('Batch', '批次'), t('Status', '状态')], rows)));
}

function renderStatus() {
  $('refresh').disabled = loading;
  $('refresh-label').textContent = loading ? t('Refreshing…', '刷新中…') : t('Refresh', '刷新');
  $('updated').textContent = updated ? t('Fetched · ', '读取于 · ') + date(updated) : '';
  $('error').hidden = !error;
  if (error) {
    const reason = typeof error === 'number' ? `HTTP ${error}` : error === 'format'
      ? t('Invalid status response', '状态响应格式错误')
      : t('Network error or timeout', '网络错误或超时');
    $('error').textContent = reason + (data
      ? t('. Showing the last successful response. Refresh to retry.', '。当前显示上次成功读取的数据，请刷新重试。')
      : t('. No status data available. Refresh to retry.', '。未取得状态数据，请刷新重试。'));
  }
}

function render() {
  document.documentElement.lang = t('en', 'zh-Hans');
  document.title = `${show(data?.cluster || 'Hybridscale')} · ${t('Fleet console', '集群控制台')}`;
  $('language').textContent = t('简体中文', 'English');
  $('language').lang = t('zh-Hans', 'en');
  $('logout').textContent = t('Sign out', '注销');
  $('label').textContent = t('Cluster console', '集群控制台');
  $('cluster').textContent = data?.cluster || 'Hybridscale';
  renderStatus();
  if (!data) {
    $('overview').replaceChildren();
    $('nav').replaceChildren();
    $('view').replaceChildren(loading ? empty(t('Loading host reports…', '正在读取主机报告…')) : div(''));
    return;
  }
  overview();
  const titles = [t('Hosts', '主机'), t('Tailnet paths', 'Tailnet 路径'), t('Upgrades', '版本升级')];
  const current = page();
  $('nav').replaceChildren(...pages.map((id, i) => {
    const a = el('a', '', titles[i]);
    a.href = '#' + id;
    if (id === current) a.setAttribute('aria-current', 'page');
    return a;
  }));
  $('view').replaceChildren(current === 'upgrades' ? upgradesView()
    : current === 'paths' ? pathsView()
    : data.nodes.length ? hostsView() : empty(t('No hosts in this topology.', '当前拓扑中没有主机。')));
}

async function refresh() {
  if (loading) return;
  loading = true;
  error = null;
  if (data) renderStatus();
  else render();
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 20000);
  try {
    const response = await fetch('/api/status', {cache: 'no-store', signal: controller.signal,
      headers: {Accept: 'application/json'}});
    if (response.status === 401 || response.status === 403) {
      data = null;
      updated = null;
      error = response.status;
      if (response.status === 401) location.assign('/oauth2/start?rd=' + encodeURIComponent('/' + location.hash));
      return;
    }
    if (!response.ok) {
      error = response.status;
      return;
    }
    const next = await response.json();
    if (!text(next?.cluster) || !Array.isArray(next.nodes) || next.nodes.some(n => !text(n?.name))
        || (next.paths != null && !Array.isArray(next.paths))) {
      error = 'format';
      return;
    }
    const changed = data?.cluster !== next.cluster;
    data = next;
    updated = Math.floor(Date.now() / 1000);
    if (changed) {
      selected = direction = null;
      query = '';
      loadPlan();
    }
  } catch (e) {
    error = e instanceof SyntaxError ? 'format' : 'network';
  } finally {
    clearTimeout(timer);
    loading = false;
    render();
  }
}

$('language').addEventListener('click', () => {
  language = t('zh', 'en');
  try { localStorage.setItem('hybridscale.language', language); } catch { /* Session only. */ }
  render();
});
$('refresh').addEventListener('click', refresh);
window.addEventListener('hashchange', render);
setInterval(() => {
  if (!document.hidden && page() === 'hosts' && !document.activeElement.matches('input')
      && (error === 503 || data?.nodes.some(node => !node.report))) refresh();
  for (const clock of document.querySelectorAll('time[datetime]')) {
    clock.textContent = age(Date.parse(clock.dateTime) / 1000);
  }
  if (timestamp(data?.expires_at) && Date.now() >= data.expires_at * 1000) {
    for (const tag of document.querySelectorAll('.expiry')) tag.hidden = false;
  }
}, 30000);
refresh();
