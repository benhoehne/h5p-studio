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

## H5P.MathDisplay

H5P.MathDisplay 1.0.50 (<https://github.com/h5p/h5p-math-display>), copyright (c) 2018 H5P, MIT License, built from its source by
`scripts/fetch-mathdisplay.sh`. It typesets formulas in H5P content. The app puts it into saved `.h5p` files and exported pages with formulas.
Paths below are in `assets/h5p/bundled-libraries/H5P.MathDisplay-1.0/`. License text: `LICENSE.txt`.

It contains MathJax 4.1.3 with its font packages, Apache License 2.0 (`dist/mathjax.LICENSE.txt`), and inside of it Speech Rule Engine,
mj-context-menu, mhchemParser, xmldom and wicked-good-xpath (`dist/mathjax-parts.LICENSES.txt`).

## Fonts of the interface

Both font families are under the SIL Open Font License, Version 1.1. The license texts are also next to the fonts.

- Montserrat 7.200 (`ui/public/fonts/Montserrat-OFL.txt`):
  Copyright 2011 The Montserrat Project Authors (https://github.com/JulietaUla/Montserrat)
- Source Sans Pro 2.020 (`ui/public/fonts/SourceSansPro-OFL.txt`):
  Copyright 2010, 2012, 2014 Adobe Systems Incorporated (http://www.adobe.com/), with Reserved Font Name 'Source'. All Rights Reserved. Source is a trademark of Adobe Systems Incorporated in the United States and/or other countries.

```
-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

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
