
### WP-14 Learner state resume (D11)

**Goal:** an answer given in the preview is still there after "Refresh Preview", and "Reset Learner State" clears it.

**Background (verified in `core/js/h5p.js`)**

- Line 2395: `contentUserDataAjax` returns "Not signed in." when `H5PIntegration.user` is undefined. Our page data has no `user`, so the player never calls the user-data routes.
- Lines 2458–2470: when `H5PIntegration.contents['cid-<id>'].contentUserData[subContentId][dataId]` is defined, H5P uses it and does not ask the server. `render_player` always sends `[{ "state": "{}" }]`.
- Saving sends a form with `data`, `preload` and `invalidate`. `data` is `0` when the state is deleted.
- Reading expects `{ "success": true, "data": … }` and treats `data === false` as "nothing stored". `get_user_data` currently answers with the string `"false"`.

**Steps**

1. `render_player`: add `"user": { "name": "H5P Studio", "mail": "studio@localhost" }` to the page data. Unverified: what else H5P does with `user` (it is used as the actor of xAPI statements, which stay inside the app).
2. `set_user_data`: when `data` is `0`, remove the entry. Otherwise store the value together with the `preload` flag.
3. `get_user_data`: answer with the boolean `false` when nothing is stored.
4. `render_player`: build `contentUserData` from the stored entries of the session. It is an array indexed by sub-content id; entry 0 is an object from data type to stored string. When nothing is stored, keep `[{ "state": "{}" }]`.
5. In `apply_editor_state`, clear `user_data` when the new params differ from the old ones. Old state for changed content makes H5P show a "content has changed" notice or restore answers that no longer fit.
6. State stays in memory for the session. It is never written into the `.h5p`.
7. Tests (router level, as in WP-04):
   - post a state, then get the player page: the page data contains the state;
   - post `data=0`: the next player page has the empty state again;
   - reading with nothing stored answers `"data": false`;
   - changing the params clears the state.

**Done when** the tests pass.

**Needs a person:** in the preview of the Guess the Answer or Blanks fixture, give an answer, wait about ten seconds (`saveFreq` is 10), press "Refresh Preview": the answer is still there. Press "Reset Learner State": it is gone.
