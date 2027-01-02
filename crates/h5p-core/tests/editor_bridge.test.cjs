// Content requests to editor_bridge.js while a field still has the focus.
// H5P takes over a text field only on its change event, which a menu shortcut does not cause.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

// The parts of H5P's text widgets and of jQuery the bridge relies on.
function addWidgets(innerWin, events) {
  const $ = (node) => ({
    0: node,
    push() {},
    val(v) {
      if (v === undefined) return node.value;
      node.value = node.tagName === 'INPUT' ? v.replace(/\n/g, '') : v;
      return this;
    },
  });
  const element = (tagName) => ({
    tagName,
    type: tagName === 'INPUT' ? 'text' : tagName.toLowerCase(),
    value: '',
    dispatchEvent: (event) => events.push(event.type),
  });
  innerWin.document.createElement = (tag) => element(tag === 'div' ? 'DIV' : tag.toUpperCase());
  const widget = (tagName, validate) => {
    function Widget(field, value, setValue) {
      Object.assign(this, { field, value, setValue });
    }
    Widget.prototype.appendTo = function () {
      this.element = element(tagName);
      this.element.value = this.value === undefined ? '' : String(this.value);
      this.errors = [];
      this.$input = $(this.element);
      this.$errors = { push: (e) => this.errors.push(e) };
    };
    Widget.prototype.validate = validate;
    return Widget;
  };
  innerWin.H5PEditor = {
    $,
    htmlspecialchars: (s) => s.replace(/</g, '&lt;').replace(/>/g, '&gt;'),
    Text: widget('INPUT', function () {
      return this.$input.val().trim();
    }),
    Textarea: widget('TEXTAREA', function () {
      return this.$input.val().trim();
    }),
    Number: widget('INPUT', function () {
      const v = this.$input.val().trim();
      if (/^[0-9]+$/.test(v)) return Number(v);
      this.$errors.push('onlyNumbers');
      return false;
    }),
    Html: widget('DIV', function () {
      this.value = this.ckeditor.getData();
      this.setValue(this.field, this.value);
      return this.value;
    }),
  };
}

function open({ widgets = false } = {}) {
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
  const events = [];
  if (widgets) addWidgets(innerWin, events);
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
    constructor(library, encoded, mount, ready) {
      this.iframeWindow = innerWin;
      if (widgets) ready.call(innerWin);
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
  return { ask, field, rich, doc, html: innerWin.H5PEditor.Html, innerWin, params, events };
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

// The recovery copy is made while the author types: it contains the open fields' text, and the
// editor is afterwards exactly as before. Stand-ins for the widgets keep the editor's behaviour:
// a field knows its place in the params only through `setValue`.
function openWithWidgets() {
  const editorState = open({ widgets: true });
  const { innerWin, params } = editorState;
  const ns = innerWin.H5PEditor;
  const add = (Widget, name, value) => {
    if (value === undefined) delete params[name];
    else params[name] = value;
    const widget = new Widget({ name }, value, (field, next) => {
      if (next === undefined) delete params[field.name];
      else params[field.name] = next;
    });
    widget.appendTo();
    return widget;
  };
  const type = (widget, text) => {
    widget.element.value = text;
    editorState.doc.activeElement = widget.element;
  };
  return { ...editorState, ns, add, type };
}

for (const [kind, before, typed, expected] of [
  ['Text', 'old', ' a <b> ', 'a &lt;b&gt;'],
  ['Text', undefined, 'first', 'first'],
  ['Text', 'old', '  ', undefined],
  ['Textarea', 'old', 'one\ntwo', 'one\ntwo'],
  ['Number', 3, '12', 12],
  ['Number', 3, '1x', 3], // Not valid: the editor would not take it over either.
]) {
  const { ask, ns, add, type, params, events } = openWithWidgets();
  const widget = add(ns[kind], 'value', before);
  type(widget, typed);
  const unchanged = JSON.stringify(params);
  const what = `${kind} ${JSON.stringify(typed)}`;
  assert.equal(ask({ strict: false, includeOpen: true }).params.value, expected, what);
  assert.equal(JSON.stringify(params), unchanged, `${what}: params as before`);
  assert.equal(widget.element.value, typed, `${what}: the field is not rewritten`);
  assert.equal(widget.errors.length, 0, `${what}: no message appears`);
  assert.deepEqual(events, [], `${what}: nothing is triggered`);
}

{
  // Rich text stays open; what the field got before is what is restored.
  const { ask, ns, add, params, field } = openWithWidgets();
  const rich = add(ns.Html, 'body', '<p>start</p>');
  rich.ckeditor = { getData: () => '<p>typed</p>' };
  ns.Html.current = rich;
  const unchanged = JSON.stringify(params);
  assert.equal(ask({ strict: false, includeOpen: true }).params.body, '<p>typed</p>');
  assert.equal(JSON.stringify(params), unchanged);
  assert.equal(ask({ strict: false }).params.body, '<p>start</p>', 'the live preview waits');
  assert.equal(ns.Html.current, rich);
  assert.equal(field.blurred, 0);
}

{
  // The first line of a new list: H5P's list keeps the place of an entry it once got, so after a
  // recovery copy the entry is there without a value. Content types fail on an empty entry.
  const { ask, ns, params } = openWithWidgets();
  const rich = new ns.Html({ name: 'line' }, undefined, (_field, value) => {
    params.lines = params.lines || [];
    params.lines[0] = value;
  });
  rich.appendTo();
  rich.ckeditor = { getData: () => '<p>typed</p>' };
  ns.Html.current = rich;
  const lines = (request) => JSON.stringify(ask({ strict: false, ...request }).params.lines);
  assert.equal(lines({}), undefined);
  assert.equal(lines({ includeOpen: true }), '["<p>typed</p>"]');
  assert.equal(lines({}), '[]', 'the preview gets no empty entry');
  assert.equal(params.lines.length, 1, 'the list of the editor stays as it is');
  params.lines[2] = null;
  assert.equal(lines({}), '[null]', 'a stored null is content');
}

{
  // The same in a list inside a list. What the preview leaves out is only left out there: saving and
  // the recovery copy still get the whole text, also after the preview has asked.
  const { ask, ns, params } = openWithWidgets();
  params.pages = [{ title: 'one', lines: ['<p>first</p>', undefined, '<p>third</p>'] }, { lines: [] }];
  const rich = new ns.Html({ name: 'line' }, undefined, (_field, value) => {
    params.pages[1].lines[0] = value;
  });
  rich.appendTo();
  rich.ckeditor = { getData: () => '<p>typed</p>' };
  ns.Html.current = rich;
  const pages = (request) => ask({ strict: false, ...request }).params.pages;
  const shown = [{ title: 'one', lines: ['<p>first</p>', '<p>third</p>'] }, { lines: [] }];
  const whole = [shown[0], { lines: ['<p>typed</p>'] }];
  for (let round = 0; round < 2; round += 1) {
    assert.deepEqual(pages({ includeOpen: true }), whole, 'recovery copy');
    assert.deepEqual(pages({}), shown, 'preview');
  }
  const saved = ask({ strict: true, commit: true }).params.pages;
  assert.equal(saved[0].lines[0], '<p>first</p>');
  assert.equal(saved[0].lines[2], '<p>third</p>');
  assert.deepEqual(saved[1], { lines: ['<p>typed</p>'] }, 'saved');
  assert.deepEqual(pages({}), whole, 'the preview shows the text once it is taken over');
}
