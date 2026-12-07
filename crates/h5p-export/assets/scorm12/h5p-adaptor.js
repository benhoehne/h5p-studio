/* Clean-room H5P xAPI -> SCORM 1.2 adaptor for H5P Studio */
(function () {
  if (typeof pipwerks === 'undefined' || !pipwerks.SCORM) {
    return;
  }

  var scorm = pipwerks.SCORM;
  scorm.version = '1.2';

  var startedAt = monotonicMs();
  var finished = false;

  function monotonicMs() {
    return typeof performance !== 'undefined' && typeof performance.now === 'function'
      ? performance.now()
      : Date.now();
  }

  function pad(num, width) {
    var s = String(num);
    while (s.length < width) {
      s = '0' + s;
    }
    return s;
  }

  function formatScorm12Time(ms) {
    var centis = Math.round(Math.max(0, ms || 0) / 10);
    var hours = Math.floor(centis / 360000);
    if (hours > 9999) {
      return '9999:59:59.99';
    }
    var rem = centis % 360000;
    var minutes = Math.floor(rem / 6000);
    var remMin = rem % 6000;
    var seconds = Math.floor(remMin / 100);
    var hundredths = remMin % 100;
    return pad(hours, 4) + ':' + pad(minutes, 2) + ':' + pad(seconds, 2) + '.' + pad(hundredths, 2);
  }

  function writeSessionTime() {
    scorm.set('cmi.core.session_time', formatScorm12Time(monotonicMs() - startedAt));
  }

  function commitWithTime() {
    writeSessionTime();
    return scorm.save();
  }

  function closeSession() {
    if (finished) {
      return;
    }
    finished = true;
    writeSessionTime();
    scorm.quit();
  }

  function readMasteryFraction() {
    var raw = parseFloat(scorm.get('cmi.student_data.mastery_score'));
    return isNaN(raw) ? undefined : raw / 100;
  }

  function handleResult(result) {
    if (!result || !result.score || typeof result.score.scaled !== 'number') {
      return;
    }
    var scaled = result.score.scaled;
    var rawScore = Math.round(scaled * 10000) / 100;
    var isCompletion = result.completion === true;
    var mastery = readMasteryFraction();
    var reachedMastery = mastery !== undefined && scaled >= mastery;

    var currentStatus = scorm.status('get');
    var alreadyDone = currentStatus === 'passed' || currentStatus === 'completed';

    var storedRaw = parseFloat(scorm.get('cmi.core.score.raw'));
    if (isCompletion || isNaN(storedRaw) || rawScore > storedRaw) {
      scorm.set('cmi.core.score.raw', String(rawScore));
      scorm.set('cmi.core.score.min', '0');
      scorm.set('cmi.core.score.max', '100');
    }

    var nextStatus;
    if (mastery === undefined) {
      nextStatus = isCompletion ? 'completed' : 'incomplete';
    } else if (reachedMastery) {
      nextStatus = 'passed';
    } else {
      nextStatus = isCompletion ? 'failed' : 'incomplete';
    }

    if (!(alreadyDone && !isCompletion && (nextStatus === 'incomplete' || nextStatus === 'failed'))) {
      scorm.status('set', nextStatus);
    }

    commitWithTime();
  }

  function startSession() {
    scorm.init();
  }

  if (typeof window !== 'undefined') {
    if (document && document.readyState === 'complete') {
      startSession();
    } else {
      window.addEventListener('load', startSession);
    }
    window.addEventListener('pagehide', closeSession);
  }

  if (typeof H5PIntegration !== 'undefined' && H5PIntegration) {
    H5PIntegration.reportingIsEnabled = true;
  }

  if (typeof H5P !== 'undefined' && H5P.externalDispatcher) {
    H5P.externalDispatcher.on('xAPI', function (event) {
      var statement = event && event.data && event.data.statement;
      if (!statement || !statement.result) {
        return;
      }
      var ext =
        statement.object &&
        statement.object.definition &&
        statement.object.definition.extensions;
      if (ext && ext['http://h5p.org/x-api/h5p-subContentId']) {
        return;
      }
      handleResult(statement.result);
    });
  }
})();
