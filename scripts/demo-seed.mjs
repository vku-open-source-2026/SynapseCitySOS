#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { createHash } from 'node:crypto';

const scenario = 'urn:ngsi-ld:HazardAlert:nchmf-cf7e5c9e38c95827';
const args = process.argv.slice(2);
const apply = args.includes('--apply');
const [alertId = scenario] = args.filter(arg => arg !== '--apply');
if (!/^urn:ngsi-ld:HazardAlert:[A-Za-z0-9._:-]{1,160}$/.test(alertId)) {
  throw new Error('Pass an existing SOS HazardAlert NGSI-LD identifier.');
}
const alertUrl = new URL('https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/entities/' + encodeURIComponent(alertId));
alertUrl.searchParams.set('options', 'keyValues');
alertUrl.searchParams.set('hours', '8760');
const response = await fetch(alertUrl, { signal: AbortSignal.timeout(15_000) });
if (!response.ok) throw new Error('Could not read the existing SOS alert (HTTP ' + response.status + ').');
const entity = await response.json();
const cap = entity.capAlert;
const info = cap?.info?.find(entry => entry.web && entry.event);
const anchor = Date.parse(cap?.sent);
if (entity.id !== alertId || entity.type !== 'HazardAlert' || !info || !Number.isFinite(anchor)) {
  throw new Error('The SOS alert must have a CAP timestamp, source URL and title.');
}
const source = new URL(info.web);
if (source.protocol !== 'https:' || !['kttv.gov.vn', 'nchmf.gov.vn'].some(domain =>
  source.hostname === domain || source.hostname.endsWith('.' + domain))) {
  throw new Error('Use a published NCHMF warning as the exercise source.');
}
const warning = { id: alertId, title: info.event, sourceUrl: source.href, sent: cap.sent,
  ...(info.expires && { expires: info.expires }), replay: true };
const eventType = ['flood', 'storm', 'landslide', 'fire', 'earthquake', 'outage', 'pollution'].includes(entity.eventType)
  ? entity.eventType : 'other';

const run = 'drill-' + createHash('sha256').update(alertId).digest('hex').slice(0, 8);
const stamp = (offset) => new Date(anchor + offset * 3_600_000).toISOString();
const stages = [
  { id: 'before', status: 'monitoring', title: 'Chuẩn bị', offset: 0 },
  { id: 'during', status: 'active', title: 'Ứng phó', offset: 2 },
  { id: 'after', status: 'resolved', title: 'Phục hồi', offset: 24 },
];
const areas = Array.from('ABCDEF', letter => 'Khu diễn tập ' + letter);
const stock = [
  ['personnel', 'Tổ cứu hộ', 6, 'người'],
  ['personnel', 'Tổ hậu cần', 8, 'người'],
  ['personnel', 'Tổ sơ tán', 5, 'người'],
  ['vehicle', 'Xe tải cứu trợ', 1, 'xe'],
  ['vehicle', 'Xe chở người', 1, 'xe'],
  ['medical_supply', 'Bộ sơ cứu', 18, 'bộ'],
  ['rescue_equipment', 'Áo phao', 32, 'cái'],
  ['communications', 'Bộ đàm', 12, 'cái'],
  ['food_supply', 'Nước uống đóng chai', 240, 'chai'],
  ['food_supply', 'Cơm ăn liền', 180, 'suất'],
  ['food_supply', 'Cháo ăn liền', 108, 'gói'],
  ['food_supply', 'Cá hộp', 144, 'hộp'],
  ['food_supply', 'Bánh dinh dưỡng', 96, 'gói'],
  ['food_supply', 'Gạo đóng túi', 80, 'kg'],
  ['food_supply', 'Sữa tiệt trùng', 120, 'hộp'],
];
const work = [
  ['personnel', 'Kiểm tra nhu cầu theo khu vực', 'critical'],
  ['vehicle', 'Điều xe đến điểm tập kết', 'high'],
  ['food_supply', 'Chuẩn bị gói thực phẩm và nước uống', 'high'],
  ['medical_supply', 'Kiểm kê vật tư sơ cứu', 'medium'],
  ['communications', 'Kiểm tra liên lạc với tổ hiện trường', 'medium'],
];
const datasets = {};
function add(dataset, id, stage, data) {
  const records = (datasets['sos-' + dataset] ??= []);
  records.push({ id, publish: false, data: { ...data, id, demo: true, training_only: true,
    metadata: { training_only: true, exercise_run: run, exercise_stage: stage } } });
}

for (const [index, area] of areas.entries()) {
  for (const [item, [kind, name, quantity, unit]] of stock.entries()) {
    const id = run + '-stock-' + (index + 1) + '-' + (item + 1);
    add('resource-units', id, 'before', { type: 'ResourceUnit', resource_code: id, name: name + ' · ' + area,
      resource_type: kind, district: area, status: item === 7 && index % 2 ? 'maintenance' : 'available',
      capacity: quantity, capacity_unit: unit, available_quantity: Math.max(1, quantity - index) });
  }
}

const focusEventId = run + '-before-1';
for (const stage of stages) {
  for (const [index, area] of areas.entries()) {
    const id = run + '-' + stage.id + '-' + (index + 1);
    const started = stamp(stage.offset);
    const title = stage.title + ' · ' + area;
    add('emergency-events', id, stage.id, { type: 'EmergencyEvent', event_code: id, title: 'Điều phối cứu trợ · ' + area,
      event_type: eventType, status: stage.status, severity: index < 2 ? 'high' : 'medium', district: area,
      started_at: started, source: 'dx-lab-demo', exercise_warning: warning,
      description: 'Kịch bản diễn tập hậu cần. Địa bàn, số liệu và nguồn lực mô phỏng.',
      ...(stage.id === 'after' && { ended_at: stamp(stage.offset + 6) }) });
    if (stage.id === 'before') continue;
    const planId = id + '-eop';
    const summary = 'Điều phối nguồn lực diễn tập và ghi nhận tình hình cho ' + area + '.';
    const complete = stage.id === 'after';
    add('eop-plans', planId, stage.id, { type: 'EOPPlan', emergency_event_id: id, title, version: 1,
      status: complete ? 'archived' : 'draft', summary, markdown_body: summary,
      actions: work.map(([resource_type, title, priority], action) => ({ action_id: 'action-' + (action + 1),
        resource_type, title, priority, description: 'Xác nhận với đầu mối diễn tập.' })) });
    for (const [task, [kind, taskTitle, priority]] of work.entries()) {
      add('dispatch-orders', id + '-task-' + (task + 1), stage.id, { type: 'DispatchOrder', emergency_event_id: id,
        eop_plan_id: planId, title: taskTitle, resource_type: kind, priority, status: complete ? 'completed' : 'pending',
        quantity: 1, assigned_resource_unit_id: null });
    }
    for (let report = 1; report <= 3; report++) {
      add('sitreps', id + '-sitrep-' + report, stage.id, { type: 'SITREP', emergency_event_id: id, title,
        status: complete ? 'archived' : 'draft', report_number: report, reporting_period_start: started,
        reporting_period_end: stamp(stage.offset + report), summary,
        numbers: { affected_people: (index + 1) * 13, evacuated_people: report * 4, injuries: index % 3 } });
    }
    if (complete) {
      add('after-action-reports', id + '-aar', stage.id, { type: 'AfterActionReport', emergency_event_id: id,
        title, status: 'archived', summary, recommendations: ['Đối chiếu tồn kho theo đơn vị đóng gói.'] });
    }
  }
}

if (apply) {
  await importExercise();
} else {
  console.log(JSON.stringify({ run, warning, focusEventId, datasets }, null, 2));
}

async function importExercise() {
  const { SOS_DEMO_DX_URL: endpoint, SOS_DEMO_TENANT: tenant, SOS_DEMO_TOKEN: token } = process.env;
  if (!endpoint || !tenant || !token) throw new Error('Set SOS_DEMO_DX_URL, SOS_DEMO_TENANT and SOS_DEMO_TOKEN for the exercise organization.');
  const base = new URL(endpoint);
  const local = ['localhost', '127.0.0.1', '[::1]'].includes(base.hostname);
  if (base.protocol !== 'https:' && !(local && base.protocol === 'http:')) throw new Error('Use an HTTPS SynapseDX URL.');
  const headers = { authorization: 'Bearer ' + token, 'content-type': 'application/json' };
  const request = async (path, options = {}) => {
    const target = new URL('/v1/capabilities/datasets/' + path, base);
    const result = await fetch(target, { headers, redirect: 'error', ...options, signal: AbortSignal.timeout(35_000) });
    const body = await result.json();
    // The bulk endpoint returns 400 when no rows were created, including on a full retry.
    if (!result.ok && !(path.endsWith('/bulk') && result.status === 400 && Array.isArray(body.errors))) {
      throw new Error(path + ' returned HTTP ' + result.status);
    }
    return body;
  };

  for (const id of Object.keys(datasets)) {
    const dataset = await request(id);
    if (dataset.id !== id || dataset.tenant !== tenant || dataset.public !== false || dataset.status !== 'draft') {
      throw new Error(id + ' must be a private draft dataset owned by the exercise organization.');
    }
  }

  const counts = {};
  for (const [id, records] of Object.entries(datasets)) {
    let created = 0;
    for (let offset = 0; offset < records.length; offset += 50) {
      const batch = records.slice(offset, offset + 50);
      const result = await request(id + '/records/bulk', { method: 'POST', body: JSON.stringify({ records: batch }) });
      if (result.total + (result.errors?.length || 0) !== batch.length) throw new Error(id + ' returned an incomplete bulk result.');
      for (const error of result.errors || []) {
        const record = batch[error.index];
        if (error.code !== 'record_already_exists' || !record) throw new Error(id + ' bulk record failed (' + error.code + ').');
        const row = await request(id + '/records/' + encodeURIComponent(record.id));
        if (row.data?.training_only !== true || row.data?.metadata?.exercise_run !== run || row.published === true) {
          throw new Error('An unrelated record already uses ' + record.id + '.');
        }
      }
      created += result.total;
    }
    counts[id] = { total: records.length, created };
  }
  console.log(JSON.stringify({ run, focusEventId, records: counts }, null, 2));
}
