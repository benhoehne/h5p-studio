/*
 * h5p-adaptor.js: reports the results of the H5P content on this page to a SCORM 1.2 LMS.
 * Load it after H5P core, the libraries and SCORM_API_wrapper.js (pipwerks.SCORM).
 */
(function () {
  'use strict';

  var SUB_CONTENT_ID = 'http://h5p.org/x-api/h5p-subContentId';
  var LONGEST_VISIT = 3599999999; // 9999:59:59.99 in hundredths of a second

  var openedAt = clock();
  var scorm = window.pipwerks && window.pipwerks.SCORM;
  var ended = false;

  // Libraries read this when they start, which is before the load event.
  if (window.H5PIntegration) {
    window.H5PIntegration.reportingIsEnabled = true;
  }

  if (scorm) {
    if (document.readyState === 'complete') {
      startSession();
    }
    else {
      window.addEventListener('load', startSession);
    }
  }

  function startSession() {
    contained(function () {
      // Without a version the wrapper prefers a SCORM 2004 API.
      scorm.version = '1.2';
      if (!scorm.init()) {
        return;
      }
      window.addEventListener('pagehide', endSession);
      if (window.H5P && window.H5P.externalDispatcher) {
        window.H5P.externalDispatcher.on('xAPI', onStatement);
      }
    });
  }

  function endSession() {
    if (ended) {
      return;
    }
    // Set first: the page can come back from the browser's cache, and quit() can fail.
    ended = true;
    contained(function () {
      storeTime();
      scorm.quit();
    });
  }

  function onStatement(event) {
    var statement = dig(event, ['data', 'statement']);
    var scaled = dig(statement, ['result', 'score', 'scaled']);
    if (ended || typeof scaled !== 'number' || !isFinite(scaled) || isPart(statement)) {
      return;
    }
    contained(function () {
      report(Math.min(Math.max(scaled, 0), 1), dig(statement, ['result', 'completion']) === true);
    });
  }

  // A parent alone does not make a part: in some packages such a statement is the only result.
  function isPart(statement) {
    return Boolean(dig(statement, ['object', 'definition', 'extensions', SUB_CONTENT_ID]));
  }

  function report(scaled, finished) {
    var percent = Math.round(scaled * 10000) / 100;
    var storedPercent = toNumber(scorm.get('cmi.core.score.raw'));
    if (finished || storedPercent === null || percent > storedPercent) {
      scorm.set('cmi.core.score.min', '0');
      scorm.set('cmi.core.score.max', '100');
      scorm.set('cmi.core.score.raw', String(percent));
    }

    var status = statusFor(scaled, finished);
    if (status !== 'incomplete' || !isDone(scorm.status('get'))) {
      scorm.status('set', status);
    }

    storeTime();
    scorm.save();
  }

  function statusFor(scaled, finished) {
    var mark = toNumber(scorm.get('cmi.student_data.mastery_score'));
    if (mark === null || mark < 0 || mark > 100) {
      return finished ? 'completed' : 'incomplete';
    }
    // The tolerance is for floating point only: 0.29 * 100 is less than 29.
    if (scaled * 100 >= mark - 1e-9) {
      return 'passed';
    }
    return finished ? 'failed' : 'incomplete';
  }

  function isDone(status) {
    return status === 'passed' || status === 'completed';
  }

  function storeTime() {
    // Rounded before it is split, so that 59.996 s becomes a minute and not 60.00 s.
    var hundredths = Math.round((clock() - openedAt) / 10);
    hundredths = Math.min(Math.max(hundredths, 0), LONGEST_VISIT);
    var seconds = Math.floor(hundredths / 100);
    scorm.set('cmi.core.session_time',
      pad(Math.floor(seconds / 3600), 4) + ':' +
      pad(Math.floor(seconds / 60) % 60, 2) + ':' +
      pad(seconds % 60, 2) + '.' +
      pad(hundredths % 100, 2));
  }

  function clock() {
    // performance.now() does not jump when the computer's clock is set.
    return window.performance && window.performance.now ? window.performance.now() : Date.now();
  }

  function pad(number, length) {
    var text = String(number);
    while (text.length < length) {
      text = '0' + text;
    }
    return text;
  }

  // Some LMSs return '80 %' or '33,3', so only the leading number counts. '' and 'null' have none.
  function toNumber(text) {
    var number = parseFloat(text);
    return isFinite(number) ? number : null;
  }

  function dig(value, keys) {
    for (var i = 0; i < keys.length && value !== undefined && value !== null; i++) {
      value = value[keys[i]];
    }
    return value;
  }

  // The content must go on when the LMS fails, e.g. because the wrapper meets a frame of another origin.
  function contained(action) {
    try {
      action();
    }
    catch (error) {
      if (window.console && window.console.warn) {
        window.console.warn('h5p-adaptor.js: not reported to the LMS', error);
      }
    }
  }
})();
