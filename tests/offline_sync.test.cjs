const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const { randomUUID } = require('node:crypto');

const html = fs.readFileSync('assets/views/layouts/base.html', 'utf8');
const start = html.indexOf('window.OfflineSync = {');
const end = html.indexOf('\n  function updateConnectionBadge()', start);
assert.ok(start >= 0 && end > start);

const values = new Map([['auth_token', 'local-test-token']]);
const localStorage = {
  getItem: key => values.get(key) ?? null,
  setItem: (key, value) => values.set(key, value),
  removeItem: key => values.delete(key),
};
const requests = [];
const alerts = [];
const context = {
  window: {},
  localStorage,
  navigator: { onLine: true },
  document: { cookie: '' },
  crypto: { randomUUID },
  alert: message => alerts.push(message),
  console,
  fetch: async (_, options) => {
    const records = JSON.parse(options.body).records;
    requests.push(records);
    if (requests.length === 1) {
      const latest = JSON.parse(localStorage.getItem('offline_records'));
      latest.push({ id: '00000000-0000-4000-8000-000000000003', type: 'cost', data: { amount: 3 } });
      localStorage.setItem('offline_records', JSON.stringify(latest));
      return { ok: true, json: async () => ({ confirmed_ids: [records[0].id], failed: 1 }) };
    }
    if (requests.length === 4) {
      return { ok: true, json: async () => ({ confirmed_ids: [records[0].id], failed: 1 }) };
    }
    return { ok: true, json: async () => ({ confirmed_ids: records.map(record => record.id), failed: 0 }) };
  },
};
vm.runInNewContext(html.slice(start, end), context);

(async () => {
  localStorage.setItem('offline_records', JSON.stringify([
    { id: '00000000-0000-4000-8000-000000000001', type: 'cost', data: { amount: 1 } },
    { id: '00000000-0000-4000-8000-000000000002', type: 'cost', data: { amount: -1 } },
  ]));
  await context.window.OfflineSync.sync();
  const pending = JSON.parse(localStorage.getItem('offline_records'));
  assert.deepEqual(pending.map(record => record.id), [
    '00000000-0000-4000-8000-000000000002',
    '00000000-0000-4000-8000-000000000003',
  ]);
  assert.equal(alerts.length, 1);

  await context.window.OfflineSync.sync();
  assert.equal(localStorage.getItem('offline_records'), null);
  assert.equal(requests.length, 2);

  localStorage.setItem('offline_records', JSON.stringify([{ type: 'cost', data: { amount: 4 } }]));
  await context.window.OfflineSync.sync();
  assert.match(requests[2][0].id, /^[0-9a-f-]{36}$/);
  assert.equal(localStorage.getItem('offline_records'), null);

  const duplicateId = '00000000-0000-4000-8000-000000000004';
  localStorage.setItem('offline_records', JSON.stringify([
    { id: duplicateId, type: 'cost', data: { amount: 4 } },
    { id: duplicateId, type: 'cost', data: { amount: 5 } },
  ]));
  await context.window.OfflineSync.sync();
  const duplicatePending = JSON.parse(localStorage.getItem('offline_records'));
  assert.equal(duplicatePending.length, 1);
  assert.notEqual(duplicatePending[0].id, duplicateId);
})().catch(error => { console.error(error); process.exitCode = 1; });
