# Third-party notices for the SCORM export

These parts are in the exporter (`crates/h5p-export`) or in the SCORM packages it writes. H5P core and the H5P libraries carry their own notices.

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

`adlcp_rootv1p2.xsd` (Advanced Distributed Learning) and `ims_xml.xsd`, `imscp_rootv1p1p2.xsd`, `imsmd_rootv1p2p1.xsd` (IMS Global Learning Consortium,
now 1EdTech) in `crates/h5p-export/assets/scorm12/`. They are taken
unchanged from simple-scorm-packager 0.2.7, with the notes they contain.
