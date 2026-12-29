// Tests for h5p-adaptor.js with the real SCORM wrapper and a stand-in LMS.
// Usage: node scorm_adaptor.test.cjs <wrapper path> <adaptor path>
// "decided" in a name marks a choice the description leaves open.
'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

const [wrapperPath, adaptorPath] = process.argv.slice(2);
if (!wrapperPath || !adaptorPath) {
  console.error('Usage: node scorm_adaptor.test.cjs <wrapper path> <adaptor path>');
  process.exit(2);
}
const wrapperCode = fs.readFileSync(wrapperPath, 'utf8');
const adaptorCode = fs.readFileSync(adaptorPath, 'utf8');

const STATUS = 'cmi.core.lesson_status';
const RAW = 'cmi.core.score.raw';
const MIN = 'cmi.core.score.min';
const MAX = 'cmi.core.score.max';
const MARK = 'cmi.student_data.mastery_score';
const TIME = 'cmi.core.session_time';
const EXIT = 'cmi.core.exit';

const PATTERNS = {
  [STATUS]: /^(passed|completed|failed|incomplete|browsed)$/,
  [RAW]: /^\d{1,3}(\.\d{1,2})?$/,
  [MIN]: /^0$/,
  [MAX]: /^100$/,
  [TIME]: /^\d{4}:[0-5]\d:[0-5]\d\.\d\d$/,
  [EXIT]: /^(suspend|logout|time-out|)$/,
};

/** SCORM 1.2 run-time that outlives a page, so that a second visit finds the stored values. */
class Lms {
  constructor(stored = {}) {
    this.values = { [STATUS]: 'not attempted', [RAW]: '', [MIN]: '', [MAX]: '', ...stored };
    this.commits = [];
    this.touched = new Set();
    this.problems = [];
    this.starts = 0;
    this.finishes = 0;
    this.running = false;
    this.error = '0';
    this.api = {
      LMSInitialize: () => {
        this.starts++;
        this.running = true;
        return this.answer('true');
      },
      LMSFinish: () => {
        this.finishes++;
        if (this.refuseFinish) return this.answer('false', '101');
        this.running = false;
        return this.answer('true');
      },
      LMSGetValue: (name) => {
        this.touched.add(name);
        if (!this.running) return this.problem(`read of ${name} outside a session`, '');
        if (name === TIME || name === EXIT) return this.problem(`read of write-only ${name}`, '');
        if (!(name in this.values)) return this.answer('', '401');
        return this.answer(this.values[name]);
      },
      LMSSetValue: (name, value) => {
        this.touched.add(name);
        if (!this.running) return this.problem(`write of ${name} outside a session`, 'false');
        if (typeof value !== 'string' || !PATTERNS[name] || !PATTERNS[name].test(value)) {
          return this.problem(`bad write ${name} = ${typeof value} ${value}`, 'false');
        }
        this.values[name] = value;
        return this.answer('true');
      },
      LMSCommit: () => {
        this.commits.push({ ...this.values });
        return this.answer('true');
      },
      LMSGetLastError: () => this.error,
      LMSGetErrorString: () => '',
      LMSGetDiagnostic: () => '',
    };
  }
  answer(value, error = '0') {
    this.error = error;
    return value;
  }
  problem(text, value) {
    this.problems.push(text);
    return this.answer(value, '401');
  }
}

/** Same dispatch contract as core's external dispatcher: synchronous, listeners in order. */
function dispatcher() {
  const listeners = [];
  return {
    on: (type, listener) => listeners.push({ type, listener }),
    off: (type, listener) => {
      const at = listeners.findIndex((l) => l.type === type && l.listener === listener);
      if (at >= 0) listeners.splice(at, 1);
    },
    trigger: (type, event) => listeners.filter((l) => l.type === type).forEach((l) => l.listener(event)),
  };
}

const usedLms = new Set();

/** Loads one page in a context of its own; `loaded: false` leaves it before the load event. */
function open(options = {}) {
  const { lms = null, wrapper = true, h5p = true, integration = true, loaded = true } = options;
  const clock = { steady: 5000, wall: 1.8e12 };
  const handlers = {};
  const page = {
    document: { readyState: options.readyState || 'loading', addEventListener() {}, removeEventListener() {} },
    console: { log() {}, warn() {}, error() {}, info() {} },
    addEventListener: (type, handler) => (handlers[type] = handlers[type] || []).push(handler),
    removeEventListener: (type, handler) => {
      handlers[type] = (handlers[type] || []).filter((h) => h !== handler);
    },
    Date: class extends Date {
      constructor(...args) {
        super(...(args.length ? args : [clock.wall]));
      }
      static now() {
        return clock.wall;
      }
    },
  };
  if (options.steadyClock !== false) page.performance = { now: () => clock.steady };
  page.window = page;
  page.parent = page;
  page.top = page;
  if (integration) page.H5PIntegration = {};
  if (h5p) page.H5P = { externalDispatcher: dispatcher() };
  if (lms) {
    usedLms.add(lms);
    page.API = lms.api;
  }
  Object.assign(page, options.extra);

  vm.createContext(page);
  if (wrapper) vm.runInContext(wrapperCode, page, { filename: 'wrapper' });
  const before = Object.keys(page);
  vm.runInContext(adaptorCode, page, { filename: 'adaptor' });
  assert.deepEqual(Object.keys(page), before, 'no new globals');

  const visit = {
    page,
    clock,
    handlers,
    fire: (type) => (handlers[type] || []).slice().forEach((h) => h.call(page, { type })),
    load() {
      page.document.readyState = 'complete';
      visit.fire('load');
    },
    leave: () => visit.fire('pagehide'),
    send: (event) => page.H5P.externalDispatcher.trigger('xAPI', event),
    result: (scaled, completion, more) => visit.send(event(scaled, completion, more)),
    finished: (scaled) => visit.result(scaled, true),
    progress: (scaled) => visit.result(scaled, false),
  };
  if (loaded) visit.load();
  return visit;
}

const PART = 'http://h5p.org/x-api/h5p-subContentId';

function event(scaled, completion, more = {}) {
  return {
    type: 'xAPI',
    data: {
      statement: {
        object: { definition: { extensions: { 'http://h5p.org/x-api/h5p-local-content-id': 1 } } },
        context: { contextActivities: { category: [{ id: 'http://h5p.org/libraries/H5P.Test-1.0' }] } },
        result: { score: { min: 0, max: 1, raw: scaled, scaled }, completion },
        ...more,
      },
    },
  };
}

const last = (lms) => lms.commits[lms.commits.length - 1];
const withMark = (mark, stored) => new Lms({ [MARK]: mark, ...stored });

const tests = [];
const test = (name, run) => tests.push({ name, run });

// 1. Version

test('1: uses SCORM 1.2 although a 2004 API is there too', () => {
  const lms = new Lms();
  const calls = [];
  const api2004 = new Proxy({}, { get: (_, name) => () => (calls.push(name), 'true') });
  const visit = open({ lms, extra: { API_1484_11: api2004 } });
  visit.finished(1);
  visit.leave();
  assert.equal(last(lms)[STATUS], 'completed');
  assert.deepEqual(calls, []);
});

test('1: finds no LMS when there is only a 2004 API', () => {
  const calls = [];
  const api2004 = new Proxy({}, { get: (_, name) => () => (calls.push(name), 'true') });
  const visit = open({ extra: { API_1484_11: api2004 } });
  visit.finished(1);
  visit.leave();
  assert.deepEqual(calls, []);
});

// 2. Session

test('2: starts at load, not before, and drops earlier results', () => {
  const lms = new Lms();
  const visit = open({ lms, loaded: false });
  visit.finished(1);
  assert.equal(lms.starts, 0);
  visit.load();
  assert.equal(lms.starts, 1);
  assert.equal(last(lms)[STATUS], 'incomplete');
  assert.equal(last(lms)[RAW], '');
  visit.finished(0.5);
  assert.equal(last(lms)[RAW], '50');
});

test('2: starts at once when the page has already loaded', () => {
  const lms = new Lms();
  const visit = open({ lms, readyState: 'complete', loaded: false });
  assert.equal(lms.starts, 1);
  visit.finished(1);
  assert.equal(last(lms)[RAW], '100');
});

test('2: waits while the page is interactive only', () => {
  const lms = new Lms();
  open({ lms, readyState: 'interactive', loaded: false });
  assert.equal(lms.starts, 0);
});

test('2: nothing throws without LMS, wrapper, H5P or H5PIntegration', () => {
  const run = (options) => {
    const visit = open(options);
    if (visit.page.H5P && visit.page.H5P.externalDispatcher) {
      visit.finished(1);
      visit.progress(0.5);
    }
    visit.leave();
  };
  run({});
  run({ wrapper: false });
  run({ wrapper: false, lms: new Lms() });
  run({ h5p: false });
  run({ h5p: false, lms: new Lms() });
  run({ h5p: false, lms: new Lms(), extra: { H5P: {} } });
  run({ integration: false, lms: new Lms() });
  run({ wrapper: false, h5p: false, integration: false });
});

test('2: a frame of another origin counts as no LMS', () => {
  const foreign = new Proxy({}, { get() { throw new Error('SecurityError'); } });
  const visit = open({ extra: { parent: foreign } });
  visit.finished(1);
  visit.leave();
});

test('2, decided: an LMS that throws does not disturb the content', () => {
  const lms = new Lms();
  const visit = open({ lms });
  lms.api.LMSSetValue = () => { throw new Error('LMS window closed'); };
  visit.finished(1);
  visit.leave();
});

test('2, decided: an LMS that refuses the session gets no values', () => {
  const lms = new Lms();
  lms.api.LMSInitialize = () => lms.answer('false', '101');
  const visit = open({ lms });
  visit.finished(1);
  visit.leave();
  assert.equal(lms.touched.size, 0);
  assert.equal(lms.commits.length, 0);
});

// 3. Reporting flag

test('3: sets reportingIsEnabled before the content starts', () => {
  assert.equal(open({ lms: new Lms(), loaded: false }).page.H5PIntegration.reportingIsEnabled, true);
  assert.equal(open({ wrapper: false, loaded: false }).page.H5PIntegration.reportingIsEnabled, true);
});

// 4. Which statements count

test('4: parts, marked by a sub content id, do not count', () => {
  const lms = new Lms();
  const visit = open({ lms });
  const commits = lms.commits.length;
  const values = { ...lms.values };
  const object = { definition: { extensions: { [PART]: 'abc' } } };
  visit.result(1, true, { object });
  visit.result(1, true, { object, context: { contextActivities: { parent: [{ id: 'x' }] } } });
  assert.equal(lms.commits.length, commits);
  assert.deepEqual(lms.values, values);
});

test('4: a parent without a sub content id does not mark a part', () => {
  const lms = new Lms();
  open({ lms }).result(0.4, true, { context: { contextActivities: { parent: [{ id: 'x' }] } } });
  assert.equal(last(lms)[RAW], '40');
  assert.equal(last(lms)[STATUS], 'completed');
});

test('4: incomplete statements neither throw nor count', () => {
  const lms = new Lms();
  const visit = open({ lms });
  const commits = lms.commits.length;
  const values = { ...lms.values };
  const statement = (value) => ({ data: { statement: value } });
  [
    undefined, null, {}, { data: null }, { data: {} }, statement(null), statement('text'), statement({}),
    statement({ result: null }), statement({ result: { completion: true } }),
    statement({ result: { completion: true, score: null } }),
    statement({ result: { completion: true, score: { raw: 1, max: 1 } } }),
  ].forEach(visit.send);
  ['1', null, undefined, NaN, true].forEach(visit.finished);
  assert.equal(lms.commits.length, commits);
  assert.deepEqual(lms.values, values);
});

test('4: a result counts without context, object or verb', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.send({ data: { statement: { result: { score: { scaled: 0.5 }, completion: true } } } });
  visit.result(0.6, true, { object: null, context: null });
  assert.equal(last(lms)[RAW], '60');
});

// 5. Score

test('5: percent with two decimals at most and no tails', () => {
  const expected = [
    [0, '0'], [1, '100'], [0.29, '29'], [0.57, '57'], [0.07, '7'], [1 / 3, '33.33'], [2 / 3, '66.67'],
    [0.6667, '66.67'], [0.125, '12.5'], [0.0001, '0.01'], [0.00001, '0'], [0.99999, '100'],
  ];
  for (const [scaled, text] of expected) {
    const lms = new Lms();
    open({ lms }).finished(scaled);
    assert.equal(last(lms)[RAW], text);
    assert.equal(last(lms)[MIN], '0');
    assert.equal(last(lms)[MAX], '100');
  }
  for (let percent = 0; percent <= 100; percent++) {
    const lms = new Lms();
    open({ lms }).finished(percent / 100);
    assert.equal(last(lms)[RAW], String(percent));
  }
});

test('5, decided: scaled outside 0 to 1 is limited', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.finished(1.5);
  assert.equal(last(lms)[RAW], '100');
  visit.finished(-0.5);
  assert.equal(last(lms)[RAW], '0');
  const commits = lms.commits.length;
  visit.finished(Infinity);
  assert.equal(lms.commits.length, commits);
});

test('5: a finished attempt stores a lower score, progress does not', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.finished(0.8);
  visit.progress(0.5);
  assert.equal(last(lms)[RAW], '80');
  visit.progress(0.9);
  assert.equal(last(lms)[RAW], '90');
  visit.finished(0.2);
  assert.equal(last(lms)[RAW], '20');
});

test('5: progress is compared as a number', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.progress(0.09);
  visit.progress(0.1);
  assert.equal(last(lms)[RAW], '10');
  visit.progress(1);
  assert.equal(last(lms)[RAW], '100');
  visit.progress(0.2);
  assert.equal(last(lms)[RAW], '100');
});

test('5: progress of 0 is stored when there is no score, and 0 is a score', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.progress(0);
  assert.equal(last(lms)[RAW], '0');
  assert.equal(last(lms)[MIN], '0');
  assert.equal(last(lms)[MAX], '100');
  visit.progress(0.01);
  assert.equal(last(lms)[RAW], '1');
});

test('5: only completion === true is a finished attempt', () => {
  for (const completion of [undefined, null, false, 'true', 1]) {
    const lms = new Lms({ [RAW]: '80' });
    open({ lms }).result(0.5, completion);
    assert.equal(last(lms)[RAW], '80');
    assert.equal(last(lms)[STATUS], 'incomplete');
  }
});

// 6. Status

test('6: the table', () => {
  const rows = [
    // mark, scaled, finished, progress
    ['', 0.5, 'completed', 'incomplete'],
    ['50', 0.6, 'passed', 'passed'],
    ['50', 0.5, 'passed', 'passed'],
    ['50', 0.4, 'failed', 'incomplete'],
    ['50', 0.4999, 'failed', 'incomplete'],
    ['50', 0.49999, 'failed', 'incomplete'],
    ['29', 0.29, 'passed', 'passed'],
    ['57', 0.57, 'passed', 'passed'],
    ['66.67', 0.6667, 'passed', 'passed'],
    ['100', 1, 'passed', 'passed'],
    ['100', 0.9999, 'failed', 'incomplete'],
    ['0', 0, 'passed', 'passed'],
    ['0.0', 0, 'passed', 'passed'],
  ];
  for (const [mark, scaled, finished, progress] of rows) {
    let lms = withMark(mark);
    open({ lms }).finished(scaled);
    assert.equal(last(lms)[STATUS], finished, `finished ${scaled}, mark "${mark}"`);
    lms = withMark(mark);
    open({ lms }).progress(scaled);
    assert.equal(last(lms)[STATUS], progress, `progress ${scaled}, mark "${mark}"`);
  }
});

test('6: every whole mark is reached by the same score', () => {
  for (let mark = 0; mark <= 100; mark++) {
    const lms = withMark(String(mark));
    open({ lms }).finished(mark / 100);
    assert.equal(last(lms)[STATUS], 'passed', `mark ${mark}`);
  }
});

test('6: an empty or missing mark is no mark', () => {
  let lms = withMark('');
  open({ lms }).finished(0);
  assert.equal(last(lms)[STATUS], 'completed');
  lms = new Lms(); // the element is unknown: error 401
  open({ lms }).finished(0);
  assert.equal(last(lms)[STATUS], 'completed');
});

test('6, decided: an unusable mark is no mark', () => {
  for (const mark of [' ', 'null', 'undefined', 'false', null, '-1', '101']) {
    const lms = withMark(mark);
    open({ lms }).finished(0);
    assert.equal(last(lms)[STATUS], 'completed', `mark "${mark}"`);
  }
});

test('6: what follows a leading number from the LMS is ignored', () => {
  for (const [mark, below, reached] of [['80 %', 0.79, 0.8], ['33,3', 0.32, 0.33], [' 70.5 points', 0.7, 0.705], ['0 %', null, 0]]) {
    const lms = withMark(mark);
    const visit = open({ lms });
    if (below !== null) {
      visit.finished(below);
      assert.equal(last(lms)[STATUS], 'failed', `${below}, mark "${mark}"`);
    }
    visit.finished(reached);
    assert.equal(last(lms)[STATUS], 'passed', `${reached}, mark "${mark}"`);
  }
  for (const stored of ['80 %', '80,5']) {
    const lms = new Lms({ [RAW]: stored });
    const visit = open({ lms });
    visit.progress(0.5);
    assert.equal(last(lms)[RAW], stored);
    visit.progress(0.9);
    assert.equal(last(lms)[RAW], '90');
  }
});

test('6: progress keeps passed and completed', () => {
  for (const status of ['passed', 'completed']) {
    for (const mark of ['', '50']) {
      const lms = withMark(mark, { [STATUS]: status });
      open({ lms }).progress(0.1);
      assert.equal(last(lms)[STATUS], status);
    }
  }
});

test('6, decided: progress that reaches the mark turns completed into passed', () => {
  const lms = withMark('50', { [STATUS]: 'completed' });
  open({ lms }).progress(0.6);
  assert.equal(last(lms)[STATUS], 'passed');
});

test('6: progress replaces failed', () => {
  const lms = withMark('50');
  const visit = open({ lms });
  visit.finished(0.1);
  assert.equal(last(lms)[STATUS], 'failed');
  visit.progress(0.05);
  assert.equal(last(lms)[STATUS], 'incomplete');
  assert.equal(last(lms)[RAW], '10');
});

test('6: a finished attempt sets its status over passed and completed', () => {
  let lms = withMark('50', { [STATUS]: 'passed' });
  open({ lms }).finished(0.1);
  assert.equal(last(lms)[STATUS], 'failed');
  lms = new Lms({ [STATUS]: 'passed' });
  open({ lms }).finished(0.1);
  assert.equal(last(lms)[STATUS], 'completed');
});

// 7. Commit

test('7: several results in a row are committed one by one, in order', () => {
  const lms = withMark('50');
  const visit = open({ lms });
  lms.commits.length = 0;
  visit.clock.steady += 1000;
  visit.progress(0.2);
  visit.clock.steady += 1000;
  visit.finished(0.7);
  visit.finished(0.3);
  visit.progress(0.1);
  const seen = lms.commits.map((c) => [c[RAW], c[STATUS], c[TIME]]);
  assert.deepEqual(seen, [
    ['20', 'incomplete', '0000:00:01.00'],
    ['70', 'passed', '0000:00:02.00'],
    ['30', 'failed', '0000:00:02.00'],
    ['30', 'incomplete', '0000:00:02.00'],
  ]);
});

// 8. Time

test('8: format, rounding and limit', () => {
  const longest = ((9999 * 60 + 59) * 60 + 59) * 1000 + 990;
  const expected = [
    [0, '0000:00:00.00'], [4, '0000:00:00.00'], [1234, '0000:00:01.23'], [1236, '0000:00:01.24'],
    [59994, '0000:00:59.99'], [59996, '0000:01:00.00'], [3599999, '0001:00:00.00'],
    [((25 * 60 + 7) * 60 + 8) * 1000 + 90, '0025:07:08.09'],
    [longest, '9999:59:59.99'], [longest + 10, '9999:59:59.99'], [longest * 5, '9999:59:59.99'],
    [-5000, '0000:00:00.00'],
  ];
  for (const [ms, text] of expected) {
    const lms = new Lms();
    const visit = open({ lms });
    visit.clock.steady += ms;
    visit.finished(1);
    assert.equal(last(lms)[TIME], text, `${ms} ms`);
  }
});

test('8: counts from the script, not from the load event', () => {
  const lms = new Lms();
  const visit = open({ lms, loaded: false });
  visit.clock.steady += 3000;
  visit.load();
  visit.finished(1);
  assert.equal(last(lms)[TIME], '0000:00:03.00');
});

test('8: ignores changes of the wall clock', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.clock.steady += 2000;
  visit.clock.wall += 9e6;
  visit.finished(1);
  assert.equal(last(lms)[TIME], '0000:00:02.00');
});

test('8: falls back to the wall clock, never negative', () => {
  const lms = new Lms();
  const visit = open({ lms, steadyClock: false });
  visit.clock.wall += 2500;
  visit.finished(1);
  assert.equal(last(lms)[TIME], '0000:00:02.50');
  visit.clock.wall -= 9e6;
  visit.finished(1);
  assert.equal(last(lms)[TIME], '0000:00:00.00');
});

// 9. End

test('9: stores the final time and ends the session once', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.finished(1);
  visit.clock.steady += 61000;
  visit.leave();
  assert.equal(last(lms)[TIME], '0000:01:01.00');
  assert.equal(last(lms)[EXIT], 'logout');
  assert.equal(lms.finishes, 1);
  const commits = lms.commits.length;
  visit.clock.steady += 1000;
  visit.leave();
  visit.finished(0.5);
  visit.leave();
  assert.equal(lms.finishes, 1);
  assert.equal(lms.commits.length, commits);
  assert.equal(lms.values[TIME], '0000:01:01.00');
  assert.equal(lms.values[RAW], '100');
});

test('9: a visit without results stores its time and stays incomplete', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.clock.steady += 5000;
  visit.leave();
  assert.equal(last(lms)[TIME], '0000:00:05.00');
  assert.equal(last(lms)[STATUS], 'incomplete');
  assert.equal(last(lms)[EXIT], 'suspend');
  assert.equal(last(lms)[RAW], '');
});

test('9, decided: once also when the LMS refuses to finish', () => {
  const lms = new Lms();
  lms.refuseFinish = true;
  const visit = open({ lms });
  visit.leave();
  const commits = lms.commits.length;
  visit.leave();
  visit.finished(1);
  assert.equal(lms.finishes, 1);
  assert.equal(lms.commits.length, commits);
});

test('9: beforeunload and unload do not end the session', () => {
  const lms = new Lms();
  const visit = open({ lms });
  visit.fire('beforeunload');
  visit.fire('unload');
  assert.equal(lms.finishes, 0);
  visit.finished(1);
  assert.equal(last(lms)[RAW], '100');
});

test('9: leaving before the load event starts nothing', () => {
  const lms = new Lms();
  open({ lms, loaded: false }).leave();
  assert.equal(lms.starts, 0);
  assert.equal(lms.finishes, 0);
});

// Second visit

test('second visit: stored values hold against progress, not against a finished attempt', () => {
  const lms = withMark('50');
  const first = open({ lms });
  first.finished(0.8);
  first.leave();

  const second = open({ lms });
  assert.equal(last(lms)[STATUS], 'passed');
  second.clock.steady += 2000;
  second.progress(0.1);
  assert.equal(last(lms)[STATUS], 'passed');
  assert.equal(last(lms)[RAW], '80');
  assert.equal(last(lms)[TIME], '0000:00:02.00');
  second.finished(0.3);
  assert.equal(last(lms)[STATUS], 'failed');
  assert.equal(last(lms)[RAW], '30');
  second.leave();
  assert.equal(lms.starts, 2);
  assert.equal(lms.finishes, 2);
});

test('second visit: without results nothing but time and exit changes', () => {
  const lms = new Lms({ [STATUS]: 'completed', [RAW]: '40', [MIN]: '0', [MAX]: '100' });
  open({ lms }).leave();
  assert.equal(last(lms)[STATUS], 'completed');
  assert.equal(last(lms)[RAW], '40');
  assert.equal(last(lms)[EXIT], 'logout');
});

let failures = 0;
for (const { name, run } of tests) {
  try {
    usedLms.clear();
    run();
    // Holds for every scenario: only known elements, valid values, nothing outside a session.
    for (const lms of usedLms) {
      assert.deepEqual(lms.problems, []);
      const allowed = [STATUS, RAW, MIN, MAX, MARK, TIME, EXIT];
      assert.deepEqual([...lms.touched].filter((name) => !allowed.includes(name)), []);
    }
    console.log(`ok   ${name}`);
  } catch (error) {
    failures++;
    console.log(`FAIL ${name}\n     ${String(error.message).split('\n').join('\n     ')}`);
  }
}
console.log(`${tests.length - failures} of ${tests.length} passed`);
process.exitCode = failures ? 1 : 0;
