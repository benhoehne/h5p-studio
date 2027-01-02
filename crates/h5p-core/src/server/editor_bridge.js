(function () {
  H5PEditor.$ = H5P.jQuery;
  H5PEditor.basePath = H5PIntegration.editor.libraryUrl;
  H5PEditor.contentId = H5PIntegration.editor.nodeVersionId;
  H5PEditor.fileIcon = H5PIntegration.editor.fileIcon;
  H5PEditor.ajaxPath = H5PIntegration.editor.ajaxPath;
  H5PEditor.filesPath = H5PIntegration.editor.filesPath;
  H5PEditor.apiVersion = H5PIntegration.editor.apiVersion;
  H5PEditor.contentLanguage = H5PIntegration.editor.language || 'en';
  H5PEditor.copyrightSemantics = H5PIntegration.editor.copyrightSemantics;
  H5PEditor.metadataSemantics = H5PIntegration.editor.metadataSemantics;
  H5PEditor.assets = H5PIntegration.editor.assets;
  H5PEditor.baseUrl = '';
  H5PEditor.enableContentHub = false;
  H5PEditor.getAjaxUrl = function (action, parameters) {
    var url = H5PIntegration.editor.ajaxPath + action;
    if (parameters !== undefined) {
      var separator = url.indexOf('?') === -1 ? '?' : '&';
      for (var property in parameters) {
        if (Object.prototype.hasOwnProperty.call(parameters, property)) {
          url += separator + property + '=' + encodeURIComponent(parameters[property]);
          separator = '&';
        }
      }
    }
    return url;
  };

  const cfg = window.__H5P_STUDIO_INIT__ || { library: '', params: '{}' };
  const mountEl = document.getElementById('h5p-editor-mount');

  const editor = new H5PEditor.Editor(cfg.library, cfg.params, mountEl, function () {
    const innerWin = this;
    // H5P writes the editor into an about:blank frame with document.write. WebKit (WKWebView,
    // WebKitGTK) then updates the frame's document URL but keeps about:blank as the source of the
    // Referer header, so requests from the frame carry none. YouTube refuses embeds without a
    // Referer ("Error 153", issue #11). Replacing the frame's history entry with its own URL makes
    // WebKit take the referrer from that URL, as Chromium already does. The default
    // strict-origin-when-cross-origin policy sends only the origin to other sites.
    try {
      innerWin.history.replaceState(innerWin.history.state, '', innerWin.location.href);
    } catch (_) {}
    window.parent.postMessage({ type: 'h5p-editor-ready' }, '*');
    try {
      trackFieldParams(innerWin.H5PEditor);
    } catch (e) {
      console.warn('Open fields will be missing in recovery copies:', e);
    }
    try {
      const reportInnerError = function (msg, url, line) {
        if (typeof window.__h5pReportClientError === 'function') {
          window.__h5pReportClientError(msg, url, line);
        } else {
          fetch(H5PIntegration.url + '/client-log/' + H5PEditor.contentId, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              source: 'editor',
              message: String(msg || 'Unknown error'),
              url: url ? String(url) : null,
              line: typeof line === 'number' ? line : null,
            }),
            keepalive: true,
          }).catch(function () {});
        }
      };
      innerWin.addEventListener(
        'error',
        function (e) {
          var targetUrl = e.target && (e.target.src || e.target.href);
          var msg =
            e.message ||
            (e.error && e.error.message) ||
            (targetUrl ? 'Failed to load ' + targetUrl : 'Script error');
          reportInnerError(
            msg,
            e.filename || targetUrl || innerWin.location.href,
            typeof e.lineno === 'number' ? e.lineno : null
          );
        },
        true
      );
      innerWin.addEventListener('unhandledrejection', function (e) {
        var r = e.reason;
        var m = r && r.message ? r.message : String(r || 'Unhandled promise rejection');
        reportInnerError(m, innerWin.location.href, null);
      });
    } catch (_) {}
    try {
      const notifyDirty = function () {
        window.parent.postMessage({ type: 'h5p-editor-dirty' }, '*');
      };
      innerWin.document.addEventListener('input', notifyDirty, true);
      innerWin.document.addEventListener('change', notifyDirty, true);
    } catch (_) {}
  });

  // H5P takes over a text field on its change event and rich text when its editor closes. A menu
  // shortcut causes neither, so the text typed last would be missing. The cursor stays in place.
  function commitActiveField() {
    const innerWin = editor.iframeWindow;
    if (!innerWin) return;
    const rich = innerWin.H5PEditor && innerWin.H5PEditor.Html && innerWin.H5PEditor.Html.current;
    if (rich) {
      rich.validate();
    }
    const el = innerWin.document.activeElement;
    const isText =
      el &&
      (el.tagName === 'TEXTAREA' ||
        (el.tagName === 'INPUT' &&
          ['checkbox', 'radio', 'file', 'button', 'submit'].indexOf(el.type) === -1));
    if (isText) {
      el.dispatchEvent(new innerWin.Event('change', { bubbles: true }));
    }
  }

  // A widget can write its parameter but not read it back. Remember what was written last, so a
  // value put in for a moment can be taken out again. The forms are built after this runs.
  function trackFieldParams(ns) {
    ['Text', 'Textarea', 'Number', 'Html'].forEach(function (kind) {
      const proto = ns && ns[kind] && ns[kind].prototype;
      if (!proto) return;
      const appendTo = proto.appendTo;
      proto.appendTo = function () {
        const field = this;
        const write = field.setValue;
        field.h5pStudio = { kind: kind, param: field.value, write: write };
        field.setValue = function (semantics, value) {
          field.h5pStudio.param = value;
          return write.apply(this, arguments);
        };
        const result = appendTo.apply(this, arguments);
        if (field.$input && field.$input[0]) {
          field.$input[0].h5pStudioField = field;
        }
        return result;
      };
    });
  }

  // The parameter a field would have if it were left now, as `{ value }`, or null when the editor
  // would not take the text over. Runs the widget's own validation on a stand-in with
  // detached elements, so nothing shows, moves or changes in the form.
  function pendingParam(innerWin, field, element) {
    const ns = innerWin.H5PEditor;
    const detached = function (tag) {
      return ns.$(innerWin.document.createElement(tag));
    };
    const kind = field.h5pStudio.kind;
    const stand = Object.create(field);
    let written = null;
    stand.$errors = detached('div');
    stand.setValue = function (semantics, value) {
      written = { value: value };
    };
    if (kind === 'Html') {
      stand.$input = detached('div');
      stand.validate();
      return written;
    }
    stand.$input = detached(element.tagName.toLowerCase());
    stand.$input.val(element.value);
    const value = stand.validate();
    if (value === false) return null;
    if (kind === 'Number') return { value: value };
    if (kind === 'Text' && value === '') return { value: undefined };
    return { value: ns.htmlspecialchars(value) };
  }

  // The fields whose text the editor has not taken over yet: the rich text editor that is open and
  // the input the cursor is in.
  function openFields(innerWin) {
    const open = [];
    const html = innerWin.H5PEditor && innerWin.H5PEditor.Html;
    const rich = html && html.current;
    if (rich && rich.ckeditor && rich.h5pStudio) {
      open.push({ field: rich, element: null });
    }
    const el = innerWin.document.activeElement;
    const field = el && el.h5pStudioField;
    if (field && field.h5pStudio.kind !== 'Html') {
      open.push({ field: field, element: el });
    }
    return open;
  }

  // Calls `read` with the open fields' text in the parameters and takes it out again.
  function readWithOpenFields(read) {
    const innerWin = editor.iframeWindow;
    const taken = [];
    try {
      (innerWin ? openFields(innerWin) : []).forEach(function (open) {
        try {
          const pending = pendingParam(innerWin, open.field, open.element);
          if (!pending) return;
          open.field.h5pStudio.write(open.field.field, pending.value);
          taken.push(open.field);
        } catch (e) {
          console.warn('Could not read an open field:', e);
        }
      });
      read();
    } finally {
      taken.reverse().forEach(function (field) {
        field.h5pStudio.write(field.field, field.h5pStudio.param);
      });
    }
  }

  // The parameters without entries of a list that have no value. H5P's list makes such an entry
  // when a later one, or an open field for a moment, gets a value. As JSON it would be `null`, and
  // content types fail on that.
  function withoutGaps(value) {
    if (Array.isArray(value)) {
      return value.filter((entry) => entry !== undefined).map(withoutGaps);
    }
    if (value === null || typeof value !== 'object') return value;
    return Object.fromEntries(Object.entries(value).map(([key, v]) => [key, withoutGaps(v)]));
  }

  function captureSnapshot() {
    var t0 = performance.now();
    var selector = editor.selector;
    var library = selector ? selector.getCurrentLibrary() || '' : '';
    var form = selector ? selector.form : undefined;
    var params = form ? form.params : null;
    var metadata = form ? form.metadata : null;
    var liveFields = [];
    try {
      if (editor.iframeWindow && editor.iframeWindow.document) {
        var doc = editor.iframeWindow.document;
        var inputs = doc.querySelectorAll('input, textarea, select');
        for (var i = 0; i < inputs.length; i++) {
          var el = inputs[i];
          if (el.type === 'checkbox' || el.type === 'radio') {
            liveFields.push(el.checked ? '1' : '0');
          } else {
            liveFields.push(el.value || '');
          }
        }
        var editables = doc.querySelectorAll('[contenteditable="true"]');
        for (var j = 0; j < editables.length; j++) {
          liveFields.push(editables[j].innerHTML || '');
        }
      }
    } catch (_) {}
    var snapshot = JSON.stringify({
      library: library,
      params: params,
      metadata: metadata,
      liveFields: liveFields,
    });
    var durationMs = Math.round((performance.now() - t0) * 100) / 100;
    var ready = Boolean(form || (!cfg.library && selector));
    return { snapshot: snapshot, durationMs: durationMs, ready: ready };
  }

  window.addEventListener('message', function (ev) {
    if (ev.source !== window.parent) return;
    const msg = ev.data;
    if (!msg || typeof msg !== 'object') return;
    if (msg.type === 'h5p-set-width') {
      var w = msg.width || '1240px';
      document.documentElement.style.setProperty('--editor-max-width', w);
      var root = document.getElementById('editor-root');
      if (root) {
        root.style.maxWidth = w;
      }
      var notifyResize = function () {
        try {
          if (editor && typeof editor.resize === 'function') {
            editor.resize(true);
          }
          if (editor && editor.iframeWindow) {
            editor.iframeWindow.dispatchEvent(new Event('resize'));
          }
          window.dispatchEvent(new Event('resize'));
        } catch (_) {}
      };
      notifyResize();
      requestAnimationFrame(notifyResize);
      return;
    }
    if (msg.type === 'h5p-request-snapshot') {
      try {
        var snap = captureSnapshot();
        window.parent.postMessage(
          {
            type: 'h5p-snapshot-response',
            requestId: msg.requestId,
            ok: true,
            snapshot: snap.snapshot,
            ready: snap.ready,
            durationMs: snap.durationMs,
          },
          '*'
        );
      } catch (e) {
        window.parent.postMessage(
          {
            type: 'h5p-snapshot-response',
            requestId: msg.requestId,
            ok: false,
            error: String(e),
          },
          '*'
        );
      }
      return;
    }
    if (msg.type === 'h5p-request-content') {
      const requestId = msg.requestId;
      // H5P tidies the form up while it checks it. Both states let the app tell that from an edit.
      const before = msg.strict ? captureSnapshot().snapshot : undefined;
      if (msg.commit) {
        try {
          commitActiveField();
        } catch (e) {
          console.warn('Could not take over the active field:', e);
        }
      }
      if (msg.strict) {
        editor.getContent(
          function (content) {
            const parsed =
              typeof content.params === 'string' ? JSON.parse(content.params) : content.params;
            window.parent.postMessage(
              {
                type: 'h5p-content-response',
                requestId,
                ok: true,
                mainLibrary: content.library,
                params: parsed.params,
                metadata: parsed.metadata,
                before,
                after: captureSnapshot().snapshot,
              },
              '*'
            );
          },
          function (err) {
            window.parent.postMessage(
              {
                type: 'h5p-content-response',
                requestId,
                ok: false,
                error: String(err),
                before,
                after: captureSnapshot().snapshot,
              },
              '*'
            );
          }
        );
      } else {
        const answer = function () {
          const selector = editor.selector;
          const lib = selector ? selector.getCurrentLibrary() : editor.getLibrary();
          const form = selector ? selector.form : undefined;
          const params = form ? form.params : undefined;
          const metadata = form ? form.metadata : undefined;
          window.parent.postMessage(
            {
              type: 'h5p-content-response',
              requestId,
              ok: !!lib && params !== undefined,
              mainLibrary: lib || '',
              params: withoutGaps(params || {}),
              metadata: metadata || {},
              error: !lib || params === undefined ? 'Select a content type first' : undefined,
            },
            '*'
          );
        };
        try {
          if (msg.includeOpen) {
            readWithOpenFields(answer);
          } else {
            answer();
          }
        } catch (e) {
          window.parent.postMessage(
            { type: 'h5p-content-response', requestId, ok: false, error: String(e) },
            '*'
          );
        }
      }
    }
  });
})();
