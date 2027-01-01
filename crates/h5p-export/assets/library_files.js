// Serves library files from the page itself. A standalone export has no libraries/ folder; the files that libraries
// ask for while they run are in `h5pStudioLibraryFiles` as data: URLs. This script swaps the address of such a file
// for its data: URL at the points where a library hands an address to the browser.
(function () {
  'use strict';

  if (typeof h5pStudioLibraryFiles !== 'object' || !h5pStudioLibraryFiles ||
      typeof H5P === 'undefined' || !H5P.getLibraryPath || !H5P.ContentType ||
      typeof H5PIntegration === 'undefined') {
    return;
  }

  // A Map, because a plain object would also "contain" names such as `constructor`.
  const files = new Map(Object.entries(h5pStudioLibraryFiles));
  const folder = H5P.getLibraryPath('');
  const base = findBase();
  const root = normalize(folder);

  // Pages opened from blob: or about: addresses can't resolve relative ones. Any stand-in host will do there: it is
  // only used for comparing. The base is read once, so that a later history.pushState() changes nothing.
  function findBase() {
    try {
      return new URL(folder, document.baseURI) && document.baseURI;
    }
    catch (e) {
      return 'https://page.invalid/';
    }
  }

  // Decodes what can be decoded; a stray % stays as it is instead of throwing.
  function decode(text) {
    return text.replace(/(?:%[0-9a-f]{2})+/gi, function (bytes) {
      try {
        return decodeURIComponent(bytes);
      }
      catch (e) {
        return bytes;
      }
    });
  }

  // One spelling for all forms of an address: absolute, decoded, without query and fragment. Doubled slashes come
  // from libraries that append '/file' to a folder address that already ends in a slash.
  function normalize(address) {
    const url = new URL(address, base);
    return url.protocol + '//' + url.host + decode(url.pathname).replace(/\/{2,}/g, '/');
  }

  // Returns the data: URL for the address of an embedded file, and every other value unchanged (the same object, not
  // a string made from it), so that the browser treats it as if this script were not there.
  function resolve(value) {
    try {
      const address = String(value).trim();
      if (/^data:/i.test(address)) {
        // A cache buster behind one of our own data: URLs would damage the base64 text.
        const own = address.split(/[?#]/, 1)[0];
        return own !== address && Array.from(files.values()).includes(own) ? own : value;
      }
      // The plain spelling first: a file name may hold a # that a URL parser takes for a fragment.
      const plain = address.startsWith(folder) && files.get(address.slice(folder.length));
      if (plain) {
        return plain;
      }
      const path = normalize(address);
      return path.startsWith(root) && files.get(path.slice(root.length)) || value;
    }
    catch (e) {
      return value; // not an address; the browser reports the error, if it is one
    }
  }

  // Proxies keep everything else about the native functions: name, length, `this`, results and errors.
  function redirectArgument(native, index) {
    return new Proxy(native, {
      apply: function (target, self, args) {
        if (args.length > index) {
          args[index] = resolve(args[index]);
        }
        return Reflect.apply(target, self, args);
      }
    });
  }

  // Exact file: a library may put the result into CSS or HTML text, so it has to be the data: URL itself.
  // Core creates a new class on every call, hence the wrapper around the factory.
  H5P.ContentType = new Proxy(H5P.ContentType, {
    apply: function (target, self, args) {
      const type = Reflect.apply(target, self, args);
      const getPath = type.prototype.getLibraryFilePath;
      type.prototype.getLibraryFilePath = function () {
        return resolve(getPath.apply(this, arguments));
      };
      return type;
    }
  });

  // Folder address plus file name: caught where the browser gets to see it.
  const elements = [
    [HTMLImageElement, 'src'],
    [HTMLMediaElement, 'src'],
    [HTMLSourceElement, 'src'],
    [HTMLScriptElement, 'src'],
    [HTMLLinkElement, 'href']
  ];
  elements.forEach(function (entry) {
    const prototype = entry[0].prototype;
    const property = Object.getOwnPropertyDescriptor(prototype, entry[1]);
    property.set = redirectArgument(property.set, 0);
    Object.defineProperty(prototype, entry[1], property);
  });

  Element.prototype.setAttribute = new Proxy(Element.prototype.setAttribute, {
    apply: function (target, self, args) {
      if (args.length > 1 && /^(src|href)$/i.test(args[0]) && elements.some(function (entry) {
        return self instanceof entry[0] && entry[1] === String(args[0]).toLowerCase();
      })) {
        args[1] = resolve(args[1]);
      }
      return Reflect.apply(target, self, args);
    }
  });

  // new Audio(address) sets the address without going through the property.
  window.Audio = new Proxy(window.Audio, {
    construct: function (target, args, newTarget) {
      return Reflect.construct(target, args.length ? [resolve(args[0])] : args, newTarget);
    }
  });

  // MathJax writes the rules for its fonts while it runs. Only pages with such fonts need this.
  if (Array.from(files.keys()).some(function (name) { return /\.(woff2?|ttf|otf)$/i.test(name); })) {
    redirectFonts();
  }

  function redirectFonts() {
    const redirectRule = function (rule) {
      return String(rule).replace(/url\(\s*(?:"([^"]*)"|'([^']*)'|([^"'()\s]+))\s*\)/gi, function (all, double, single, bare) {
        const address = double || single || bare || '';
        const own = resolve(address);
        return own === address ? all : 'url("' + own + '")';
      });
    };
    CSSStyleSheet.prototype.insertRule = new Proxy(CSSStyleSheet.prototype.insertRule, {
      apply: function (target, self, args) {
        if (args.length) {
          args[0] = redirectRule(args[0]);
        }
        return Reflect.apply(target, self, args);
      }
    });
    // Rules in the text of a new style element. Single rules are replaced: a new text would drop those that a script
    // has added since.
    new MutationObserver(function (mutations) {
      mutations.forEach(function (mutation) {
        mutation.addedNodes.forEach(function (node) {
          const sheet = node instanceof HTMLStyleElement && node.sheet;
          for (let i = 0; sheet && i < sheet.cssRules.length; i++) {
            const text = sheet.cssRules[i] instanceof CSSFontFaceRule && sheet.cssRules[i].cssText;
            if (text && redirectRule(text) !== text) {
              sheet.deleteRule(i);
              sheet.insertRule(text, i);
            }
          }
        });
      });
    }).observe(document, { childList: true, subtree: true });
  }

  XMLHttpRequest.prototype.open = redirectArgument(XMLHttpRequest.prototype.open, 1);

  window.fetch = new Proxy(window.fetch, {
    apply: function (target, self, args) {
      if (args[0] instanceof Request) {
        const address = resolve(args[0].url);
        if (address !== args[0].url) {
          try {
            args[0] = new Request(address, args[0]); // keeps method, headers, signal and so on
          }
          catch (e) {
            return Promise.reject(e); // for example a body that was already used
          }
        }
      }
      else if (args.length) {
        args[0] = resolve(args[0]);
      }
      return Reflect.apply(target, self, args);
    }
  });
})();
