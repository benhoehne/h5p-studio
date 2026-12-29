# Third-party notices

Software by others in H5P Studio and in the packages it exports. Paths starting with `assets/` are folders of the installed app.
This file does not list the Rust crates and npm packages the app is built with.

## H5P core and H5P editor

H5P core 1.28 (<https://github.com/h5p/h5p-php-library>) by Joubel and contributors, GNU General Public License version 3. License text:
`assets/h5p/core/LICENSE.txt`. The fonts in core have their own license files in `assets/h5p/core/fonts/`.

H5P editor, release moodle-1.28.2 (<https://github.com/h5p/h5p-editor-php-library>), by Joubel and contributors. Its `composer.json` states GPL-3.0, its README the
MIT License. It contains a build of CKEditor 5 by CKSource (<https://ckeditor.com/legal/ckeditor-licensing-options>).

Some core and library files are changed in small places when they are loaded, see `docs/compat-hotfixes.md` in the source code of H5P Studio.

Exported pages contain H5P core and the H5P libraries of the content. Each embedded file has a notice with its source, author and license, and the license
texts are in a comment at the end of the page.

## MathJax

MathJax 2.7.9 (<https://www.mathjax.org>), a selection of its files, Apache License 2.0. License text: `assets/h5p/mathjax/LICENSE`.

## SCORM API wrapper

`crates/h5p-export/assets/scorm12/SCORM_API_wrapper.js`, version 1.1.20180906, unchanged. Copyright (c) Philip Hutchison, MIT-style license:
<http://pipwerks.mit-license.org/>. Source: <https://github.com/pipwerks/scorm-api-wrapper>.

## simple-scorm-packager

The structure of the manifest written by `crates/h5p-export/src/scorm.rs` follows version 0.2.7 of this package.

```
The MIT License (MIT)

Copyright (c) 2022 lmihaidaniel <lacatusu.mihai.daniel@gmail.com>

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## SCORM 1.2 schema files

Four files in `crates/h5p-export/assets/scorm12/`, also in every SCORM package the app exports. They are taken unchanged from
simple-scorm-packager 0.2.7 (MIT License, see above), with the notes they contain.

- `imscp_rootv1p1p2.xsd`, `imsmd_rootv1p2p1.xsd`, `ims_xml.xsd`: from the IMS Global Learning Consortium, now 1EdTech Consortium. 1EdTech's
  specification license: <https://www.1edtech.org/standards/specification-license>. 1EdTech's page on the use of its documents says that anyone can
  distribute them as is: <https://www.1edtech.org/policy/how-to-use-1edtech-documents>.
- `adlcp_rootv1p2.xsd`: from the Advanced Distributed Learning (ADL) Initiative. The file states no license. According to
  <https://github.com/adlnet>, the initiative has been shut down.
