/* Clean-room runtime resource resolver for standalone H5P HTML/SCORM exports */
(function () {
  if (typeof H5P === 'undefined' || typeof furtherH5PInlineResources === 'undefined') {
    return;
  }

  H5P.ContentType = function (isRootLibrary) {
    function ContentType() {}
    ContentType.prototype = new H5P.EventDispatcher();
    ContentType.prototype.isRoot = function () {
      return isRootLibrary;
    };
    ContentType.prototype.getLibraryFilePath = function (filePath) {
      var key = this.libraryInfo.versionedNameNoSpaces + '/' + filePath;
      return furtherH5PInlineResources[key] || key;
    };
    return ContentType;
  };

  function resolveInlineAsset(raw) {
    if (typeof raw !== 'string') {
      return raw;
    }
    var val = raw;
    var basePath = window.location.href.substring(0, window.location.href.lastIndexOf('/'));
    if (basePath && val.indexOf(basePath + '/') === 0) {
      val = val.substring(basePath.length + 1);
    }
    var m = val.match(/^(?:\.\/)?libraries\/([^?]+)(?:\?.*)?$/);
    if (m && furtherH5PInlineResources[m[1]]) {
      return furtherH5PInlineResources[m[1]];
    }
    if (furtherH5PInlineResources[val]) {
      return furtherH5PInlineResources[val];
    }
    return raw;
  }

  var nativeScriptSetAttr = HTMLScriptElement.prototype.setAttribute;
  HTMLScriptElement.prototype.setAttribute = function (name, value) {
    if (name === 'src') {
      value = resolveInlineAsset(String(value));
    }
    return nativeScriptSetAttr.call(this, name, value);
  };
  var scriptSrcDesc = Object.getOwnPropertyDescriptor(HTMLScriptElement.prototype, 'src');
  if (scriptSrcDesc && scriptSrcDesc.configurable) {
    Object.defineProperty(HTMLScriptElement.prototype, 'src', {
      configurable: true,
      get: scriptSrcDesc.get,
      set: function (value) {
        this.setAttribute('src', value);
      }
    });
  }

  var nativeLinkSetAttr = HTMLLinkElement.prototype.setAttribute;
  HTMLLinkElement.prototype.setAttribute = function (name, value) {
    if (name === 'href') {
      value = resolveInlineAsset(String(value));
    }
    return nativeLinkSetAttr.call(this, name, value);
  };
  var linkHrefDesc = Object.getOwnPropertyDescriptor(HTMLLinkElement.prototype, 'href');
  if (linkHrefDesc && linkHrefDesc.configurable) {
    Object.defineProperty(HTMLLinkElement.prototype, 'href', {
      configurable: true,
      get: linkHrefDesc.get,
      set: function (value) {
        this.setAttribute('href', value);
      }
    });
  }

  if (typeof window.fetch === 'function') {
    var nativeFetch = window.fetch.bind(window);
    window.fetch = function () {
      var args = Array.prototype.slice.call(arguments);
      if (args.length >= 1 && typeof args[0] === 'string') {
        var resolved = resolveInlineAsset(args[0]);
        if (resolved !== args[0]) {
          args[0] = resolved;
        }
      }
      return nativeFetch.apply(window, args);
    };
  }
})();
