// Settings of an exported page that depend on the address it is open at. Runs after core and the libraries and before
// core starts the content.
(function () {
  'use strict';

  const content = Object.values(H5PIntegration.contents)[0];
  const address = location.href;
  const fragmentAt = address.includes('#') ? address.indexOf('#') : address.length;
  const page = address.slice(0, fragmentAt);
  const fragment = address.slice(fragmentAt);

  // Folder of the page, with a slash at the end. A page opened from a blob: address has none; paths stay relative then.
  let folder = '';
  try {
    folder = new URL('.', document.baseURI).href;
  }
  catch (e) {
    // no folder
  }

  // Core puts protocol and host in front of a content address without protocol. That loses the folder on a web server
  // and gives a broken address for file://, so core gets the complete one.
  content.contentUrl = folder.replace(/\/$/, '');

  // Core's version returns nothing without a content id and does not know data: and blob: addresses. There is only one
  // content in this page, so the id is not needed.
  H5P.getPath = function (path) {
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(path)) {
      return path;
    }
    return folder + path.replace(/^\/+/, '').replace(/#tmp$/, '');
  };

  // Names the content and the site in xAPI statements. The query may hold session data of the site, so it is left out.
  content.url = page.split('?', 1)[0];
  H5PIntegration.siteUrl = folder;

  if (new URLSearchParams(location.search).getAll('embed').includes('true')) {
    content.displayOptions.embed = false;
  }
  else if (content.displayOptions.embed) {
    content.embedCode = embedCode();
  }

  // Core replaces the first :w and :h with the size, so they have to stand before the address and the title, which may
  // contain the same characters.
  function embedCode() {
    const source = page + (page.includes('?') ? '&' : '?') + 'embed=true' + fragment;
    return '<iframe width=":w" height=":h" src="' + escapeAttribute(source) + '" title="' +
      escapeAttribute(document.title) + '" frameborder="0" allowfullscreen="allowfullscreen" allow="fullscreen"></iframe>';
  }

  function escapeAttribute(text) {
    return text.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/'/g, '&#39;')
      .replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  // In a frame, core leaves it to a script in the outer page to report a new size. An LMS or a page with the plain embed
  // code has no such script. Only the width counts: the outer script, if there is one, changes the height itself.
  if (H5P.isFramed) {
    let width = window.innerWidth;
    window.addEventListener('resize', function () {
      if (window.innerWidth !== width) {
        width = window.innerWidth;
        H5P.instances.forEach(function (instance) {
          H5P.trigger(instance, 'resize');
        });
      }
    });
  }
})();
