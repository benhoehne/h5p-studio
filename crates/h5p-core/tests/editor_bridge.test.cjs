// Content requests to editor_bridge.js while a field still has the focus.
// H5P takes over a text field only on its change event, which a menu shortcut does not cause.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

function open() {
  const params = { text: 'old' };
  const field = {
    tagName: 'INPUT',
    type: 'text',
    value: 'old',
    blurred: 0,
    dispatchEvent(event) {
      assert.equal(event.type, 'change');
      assert.equal(event.bubbles, true);
      params.text = this.value;
    },
    blur() {
      this.blurred += 1;
    },
  };
  const rich = {
    validate() {
      params.text = 'rich';
    },
  };
  const doc = { activeElement: field, addEventListener() {} };
  const innerWin = {
    document: doc,
    H5PEditor: { Html: {} },
    Event: class {
      constructor(type, init) {
        this.type = type;
        this.bubbles = init.bubbles;
      }
    },
  };
  const answers = [];
  const parent = { postMessage: (m) => answers.push(JSON.parse(JSON.stringify(m))) };
  let listener;
  const window = {
    parent,
    addEventListener: (type, fn) => {
      if (type === 'message') listener = fn;
    },
  };
  class Editor {
    constructor() {
      this.iframeWindow = innerWin;
      this.selector = {
        form: { params, metadata: { title: 'T' } },
        getCurrentLibrary: () => 'H5P.Test 1.0',
      };
    }
    getContent(done) {
      done({ library: 'H5P.Test 1.0', params: { params, metadata: {} } });
    }
  }
  vm.runInNewContext(fs.readFileSync(process.argv[2], 'utf8'), {
    window,
    document: { getElementById: () => ({}) },
    H5P: {},
    H5PEditor: { Editor },
    H5PIntegration: { editor: {} },
    console,
    performance,
  });
  const ask = (request) => {
    listener({ source: parent, data: { type: 'h5p-request-content', requestId: 1, ...request } });
    return answers.at(-1);
  };
  return { ask, field, rich, doc, html: innerWin.H5PEditor.Html };
}

for (const strict of [true, false]) {
  const { ask, field, doc, rich, html } = open();
  field.value = 'new';
  assert.equal(ask({ strict }).params.text, 'old', 'a look in the background changes nothing');
  assert.equal(ask({ strict, commit: true }).params.text, 'new');
  assert.equal(doc.activeElement, field);
  assert.equal(field.blurred, 0, 'the cursor stays in the field');
  doc.activeElement = { tagName: 'DIV', dispatchEvent: () => assert.fail('no change event') };
  html.current = rich;
  assert.equal(ask({ strict, commit: true }).params.text, 'rich');
}

const { ask, field, doc } = open();
for (const type of ['checkbox', 'radio', 'file', 'button']) {
  Object.assign(field, { type, dispatchEvent: () => assert.fail(type) });
  assert.equal(ask({ strict: false, commit: true }).ok, true);
}
doc.activeElement = null;
assert.equal(ask({ strict: false, commit: true }).ok, true);
