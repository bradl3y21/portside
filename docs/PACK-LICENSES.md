# Knowledge pack licenses

Status: **audited**, 2026-12-03. Source of truth: each local pack's
`manifest.json`; the repeatable check is `python tools/audit_packs.py
--fail-on-restricted`.

## Publishing rule

Generated packs are **not** part of the client repository or any published
knowledge-hub repository. A private GitHub repository does not grant
redistribution rights. Publish the importers, manifests and this audit only;
build packs locally from the official sources.

Do not commit packs marked **RESTRICTED**, and resolve **MISSING**/**VERIFY**
entries with the upstream license text before any pack is published.

## Restricted

These packs must never be redistributed:

- `roadside-picnic-private` - purchased EPUB, personal-use-only.
- `the-return` - private project documentation, do not redistribute.
- `java-25` - Oracle Java documentation, not redistributable.
- `swift-stdlib` - Apple documentation, local use only.
- `matlab-links` - MathWorks; metadata/links only, no content redistributed.

## Verify before publishing

- `blender-5.2` - confirm the Blender API documentation license and attribution.
- `blender-mcp-2.4` - confirm the addon and docs licenses.
- `blender-skill` - confirm the skill source license.
- `objective-c-gnustep` - confirm the GNUstep documentation license text.
- `quality-core` - merge of OWASP, WCAG, Google style, Rust API, Effective Go,
  web.dev and 12-Factor; expand per-source notices.
- `quality-web-design` - merge of MDN, GOV.UK and web.dev; expand per-source
  notices.
- `raea-0.1.11` - confirm the raea documentation license.
- `devdocs-crystal` and `devdocs-haskell~9` - manifests have no license text;
  resolve from the upstream source before any redistribution.

## Audit

| Status | Pack | Version | License | Source | Items | MiB |
| --- | --- | --- | --- | --- | ---: | ---: |
| VERIFY | `blender-5.2` | 5.2.2 | Blender documentation; see source | https://docs.blender.org/api/5.2/ | 2149 | 8.9 |
| VERIFY | `blender-mcp-2.4` | 2.4.1 | MIT / GPL-3.0 addon; see source | %TEMP%\opencode/blender-mcp | 21 | 0.0 |
| OK | `blender-modules-5.2` | 5.2.2 | Blender source (GPL); local use | C:\Program Files\Blender Foundation\Blender 5.2\5.2\scripts\modules | 180 | 0.4 |
| VERIFY | `blender-skill` | 5.2 | see source | %USERPROFILE%/.claude/skills/blender | 303 | 0.3 |
| OK | `cobol-gnucobol` | current | GFDL (GnuCOBOL docs) | https://gnucobol.sourceforge.io/ | 47 | 1.3 |
| OK | `csharp-dotnet` | current | CC BY 4.0 (docs repository) | https://github.com/dotnet/docs | 24712 | 31.0 |
| OK | `devdocs-angular` | 22.3.0 | Super-powered by Google &copy;2010&ndash;2025. Code licensed under an MIT-style License. Documentation licensed under CC BY 4.0. | https://devdocs.io/angular/ | 1249 | 4.7 |
| OK | `devdocs-bash` | 5.3 | Copyright &copy; 2000, 2001, 2002, 2007, 2008 Free Software Foundation, Inc. Licensed under the GNU Free Documentation License. | https://devdocs.io/bash/ | 132 | 0.6 |
| OK | `devdocs-c` | current | &copy; cppreference.com Licensed under the Creative Commons Attribution-ShareAlike Unported License v3.0. | https://devdocs.io/c/ | 642 | 2.3 |
| OK | `devdocs-clojure~1.11` | 1.11 | &copy; Rich Hickey Licensed under the Eclipse Public License 1.0. | https://devdocs.io/clojure~1.11/ | 24 | 0.3 |
| OK | `devdocs-cpp` | current | &copy; cppreference.com Licensed under the Creative Commons Attribution-ShareAlike Unported License v3.0. | https://devdocs.io/cpp/ | 5658 | 19.6 |
| MISSING | `devdocs-crystal` | 1.22.3 |  | https://devdocs.io/crystal/ | 891 | 6.3 |
| OK | `devdocs-css` | current | &copy; 2005&ndash;2025 MDN contributors. Licensed under the Creative Commons Attribution-ShareAlike License v2.5 or later. | https://devdocs.io/css/ | 1029 | 6.6 |
| OK | `devdocs-dart~3` | 3.14.1 | &copy; 2012 the Dart project authors Licensed under the BSD 3-Clause "New" or "Revised" License. | https://devdocs.io/dart~3/ | 12973 | 15.4 |
| OK | `devdocs-django~6.1` | 6.1 | &copy; Django Software Foundation and individual contributors Licensed under the BSD License. | https://devdocs.io/django~6.1/ | 239 | 3.6 |
| OK | `devdocs-elixir~1.20` | 1.20.5 | &copy; 2012-2026 The Elixir Team Licensed under the Apache License, Version 2.0. | https://devdocs.io/elixir~1.20/ | 223 | 2.5 |
| OK | `devdocs-erlang~29` | 29.1.1 | &copy; 2010&ndash;2026 Ericsson AB Licensed under the Apache License, Version 2.0. | https://devdocs.io/erlang~29/ | 596 | 10.0 |
| OK | `devdocs-express` | 5.2.1 | &copy; 2017 StrongLoop, IBM, and other expressjs.com contributors. Licensed under the Creative Commons Attribution-ShareAlike License v3.0. | https://devdocs.io/express/ | 24 | 0.2 |
| OK | `devdocs-flask` | 3.1.1 | &copy; 2010 Pallets Licensed under the BSD 3-clause License. | https://devdocs.io/flask/ | 59 | 0.6 |
| OK | `devdocs-git` | 2.56.1 | &copy; 2005&ndash;2026 Linus Torvalds and others Licensed under the GNU General Public License version 2. | https://devdocs.io/git/ | 209 | 3.4 |
| OK | `devdocs-go` | 1.27.0 | &copy; Google, Inc. Licensed under the Creative Commons Attribution License 3.0. | https://devdocs.io/go/ | 199 | 3.4 |
| MISSING | `devdocs-haskell~9` | 9.14.1 |  | https://devdocs.io/haskell~9/ | 629 | 12.4 |
| OK | `devdocs-html` | current | &copy; 2005&ndash;2026 MDN contributors. Licensed under the Creative Commons Attribution-ShareAlike License v2.5 or later. | https://devdocs.io/html/ | 257 | 1.9 |
| OK | `devdocs-javascript` | current | &copy; 2005&ndash;2025 MDN contributors. Licensed under the Creative Commons Attribution-ShareAlike License v2.5 or later. | https://devdocs.io/javascript/ | 1301 | 5.5 |
| OK | `devdocs-julia~1.13` | 1.13.4 | &copy; 2009&ndash;2026 Jeff Bezanson, Stefan Karpinski, Viral B. Shah, and other contributors Licensed under the MIT License. | https://devdocs.io/julia~1.13/ | 101 | 2.9 |
| OK | `devdocs-kotlin~1.9` | 1.9.0 | &copy; 2010&ndash;2026 JetBrains s.r.o. and Kotlin Programming Language contributors Licensed under the Apache License, Version 2.0. | https://devdocs.io/kotlin~1.9/ | 4338 | 11.4 |
| OK | `devdocs-lua~5.4` | 5.4.1 | &copy; 1994&ndash;2025 Lua.org, PUC-Rio. Licensed under the MIT License. | https://devdocs.io/lua~5.4/ | 1 | 0.3 |
| OK | `devdocs-nim` | 2.4.2 | &copy; 2006&ndash;2024 Andreas Rumpf Licensed under the MIT License. | https://devdocs.io/nim/ | 373 | 3.6 |
| OK | `devdocs-node` | 26.3.1 | &copy; Joyent, Inc. and other Node contributors Licensed under the MIT License. Node.js is a trademark of Joyent, Inc. and is used with its permission. We are not endorsed by or affiliated with Joyent. | https://devdocs.io/node/ | 65 | 3.5 |
| OK | `devdocs-ocaml` | 5.5 | &copy; 1995-2026 INRIA. | https://devdocs.io/ocaml/ | 617 | 3.7 |
| OK | `devdocs-perl~5.44` | 5.44.0 | &copy; 1993&ndash;2026 Larry Wall and others Licensed under the GNU General Public License version 1 or later, or the Artistic License. The Perl logo is a trademark of the Perl Foundation. | https://devdocs.io/perl~5.44/ | 863 | 12.1 |
| OK | `devdocs-php` | 8.6 | &copy; 1997&ndash;2026 The PHP Documentation Group Licensed under the Creative Commons Attribution License v3.0 or later. | https://devdocs.io/php/ | 7844 | 13.9 |
| OK | `devdocs-postgresql~18` | 18.7 | &copy; 1996&ndash;2026 The PostgreSQL Global Development Group Licensed under the PostgreSQL License. | https://devdocs.io/postgresql~18/ | 683 | 5.1 |
| OK | `devdocs-python~3.13` | 3.13.8 | &copy; 2001 Python Software Foundation Licensed under the PSF License. | https://devdocs.io/python~3.13/ | 480 | 8.6 |
| OK | `devdocs-r` | 4.4.2 | Copyright (&copy;) 1999û2012 R Foundation for Statistical Computing. Licensed under the GNU General Public License. | https://devdocs.io/r/ | 2589 | 8.4 |
| OK | `devdocs-react` | 19.3 | &copy; 2013&ndash;present Facebook Inc. Licensed under the Creative Commons Attribution 4.0 International Public License. | https://devdocs.io/react/ | 182 | 2.0 |
| OK | `devdocs-ruby~4.0` | 4.0.1 | Ruby Core &copy; 1993&ndash;2025 Yukihiro Matsumoto Licensed under the Ruby License. Ruby Standard Library &copy; contributors Licensed under their own licenses. | https://devdocs.io/ruby~4.0/ | 421 | 4.4 |
| OK | `devdocs-rust` | 1.100.1 | &copy; 2010 The Rust Project Developers Licensed under the Apache License, Version 2.0 or the MIT license, at your option. | https://devdocs.io/rust/ | 2908 | 21.8 |
| OK | `devdocs-scala~3` | 3.10.1 | &copy; 2002-2022 EPFL, with contributions from Lightbend. Licensed under the Apache License, Version 2.0. | https://devdocs.io/scala~3/ | 1905 | 2.1 |
| OK | `devdocs-sqlite` | 3.54.0 | SQLite is in the Public Domain. | https://devdocs.io/sqlite/ | 553 | 4.8 |
| OK | `devdocs-svelte` | 5.59.2 | &copy; 2016û2025 Rich Harris and contributors Licensed under the MIT License. | https://devdocs.io/svelte/ | 87 | 0.3 |
| OK | `devdocs-typescript` | 7.0.2 | &copy; 2012-2026 Microsoft Licensed under the Apache License, Version 2.0. | https://devdocs.io/typescript/ | 79 | 1.1 |
| OK | `devdocs-vue~3` | 3.5.46 | &copy; 2018-present, Yuxi (Evan) You and Vue contributors Licensed under the MIT License. | https://devdocs.io/vue~3/ | 81 | 0.7 |
| OK | `devdocs-zig` | 0.17.1 | &copy; 2015û2026, Zig contributors Licensed under the MIT License. | https://devdocs.io/zig/ | 1 | 0.4 |
| OK | `fortran-gfortran` | current | GFDL (GCC docs) | https://gcc.gnu.org/onlinedocs/gfortran/ | 220 | 0.5 |
| RESTRICTED | `java-25` | 25 | Oracle Java documentation; see source | https://docs.oracle.com/en/java/javase/25/docs/api/ | 2141 | 24.2 |
| RESTRICTED | `matlab-links` | current | MathWorks; link-only, not redistributed | https://www.mathworks.com/help/matlab/ | 3 | 0.0 |
| VERIFY | `objective-c-gnustep` | current | GNUstep documentation; see source | https://www.gnustep.org/resources/documentation/Developer/Base/ | 649 | 10.9 |
| OK | `octave` | current | GFDL (Octave docs) | https://docs.octave.org/latest/ | 516 | 3.1 |
| OK | `powershell` | current | CC BY 4.0 (docs repository) | https://github.com/MicrosoftDocs/PowerShell-Docs | 23997 | 40.1 |
| VERIFY | `quality-core` | current | mixed; see each source pack | multiple; see sources | 1947 | 6.6 |
| VERIFY | `quality-web-design` | current | mixed; see each source pack | multiple; see sources | 2901 | 4.6 |
| VERIFY | `raea-0.1.11` | 0.1.11 | raea docs; see source | %USERPROFILE%/.claude/skills/raea | 718 | 1.0 |
| RESTRICTED | `roadside-picnic-private` | 1972 English edition | personal-use-only; do not redistribute | Purchased EPUB, personal reference only | 5 | 0.3 |
| OK | `swift-book` | current | Apache-2.0 (see repository) | https://github.com/swiftlang/swift-book | 318 | 1.9 |
| RESTRICTED | `swift-stdlib` | current | Apple documentation; local use | https://developer.apple.com/documentation/swift | 1210 | 1.1 |
| RESTRICTED | `the-return` | working 2026-12-01 | private project; do not redistribute | %USERPROFILE%/Documents/raea/portside/projects/the-return/docs | 139 | 0.2 |

summary: MISSING=2, OK=43, RESTRICTED=5, VERIFY=7
