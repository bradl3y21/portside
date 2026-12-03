# Language and Framework Packs

Status: **installed**, 2026-12-01  
Location: `%LOCALAPPDATA%\llm-client\docs`  
Total: **52 packs, ~345 MB of JSONL**  
Loading: lazy — manifests are scanned at startup; the BM25 index loads on the
first `docs_*` call.

## Languages

| Language | Pack | Source |
| --- | --- | --- |
| Python 3.13 | `devdocs-python~3.13` | DevDocs |
| JavaScript | `devdocs-javascript` | DevDocs / MDN |
| TypeScript | `devdocs-typescript` | DevDocs |
| Node.js | `devdocs-node` | DevDocs |
| C | `devdocs-c` | DevDocs |
| C++ | `devdocs-cpp` | DevDocs |
| Rust | `devdocs-rust` | DevDocs |
| Go | `devdocs-go` | DevDocs |
| PHP | `devdocs-php` | DevDocs |
| Ruby 4.0 | `devdocs-ruby~4.0` | DevDocs |
| Kotlin 1.9 | `devdocs-kotlin~1.9` | DevDocs |
| Dart 3 | `devdocs-dart~3` | DevDocs |
| Scala 3 | `devdocs-scala~3` | DevDocs |
| R | `devdocs-r` | DevDocs |
| Perl 5.44 | `devdocs-perl~5.44` | DevDocs |
| Erlang 29 | `devdocs-erlang~29` | DevDocs |
| Elixir 1.20 | `devdocs-elixir~1.20` | DevDocs |
| Julia 1.13 | `devdocs-julia~1.13` | DevDocs |
| Lua 5.4 | `devdocs-lua~5.4` | DevDocs |
| Clojure 1.11 | `devdocs-clojure~1.11` | DevDocs |
| Zig | `devdocs-zig` | DevDocs |
| Nim | `devdocs-nim` | DevDocs |
| OCaml | `devdocs-ocaml` | DevDocs |
| Crystal | `devdocs-crystal` | DevDocs |
| Haskell 9 | `devdocs-haskell~9` | DevDocs |
| Bash | `devdocs-bash` | DevDocs |
| SQLite | `devdocs-sqlite` | DevDocs |
| PostgreSQL 18 | `devdocs-postgresql~18` | DevDocs |
| Git | `devdocs-git` | DevDocs |
| Java 25 | `java-25` | Oracle Javadoc (core + desktop) |
| C# / .NET | `csharp-dotnet` | dotnet/docs Markdown |
| Swift | `swift-book`, `swift-stdlib` | Swift book + Apple DocC stdlib |
| PowerShell | `powershell` | MicrosoftDocs/PowerShell-Docs |
| Fortran | `fortran-gfortran` | GCC gfortran docs |
| COBOL | `cobol-gnucobol` | GnuCOBOL manual/guide |
| Objective-C | `objective-c-gnustep` | GNUstep Base/API |
| MATLAB | `matlab-links`, `octave` | Link-only MathWorks + GNU Octave |

## Web / frameworks

- HTML (`devdocs-html`), CSS (`devdocs-css`)
- React 19 (`devdocs-react`), Vue 3 (`devdocs-vue~3`), Angular 22
  (`devdocs-angular`), Svelte 5 (`devdocs-svelte`)
- Node/Express (`devdocs-node`, `devdocs-express`)
- Django 6.1 (`devdocs-django~6.1`), Flask 3.1 (`devdocs-flask`)

## Blender

- Official Blender 5.2 Python API (`blender-5.2`, 2,149 pages)
- Installed modules (`blender-modules-5.2`, 180 entries)
- Curated 5.2 gotchas (`blender-5.2/portside/gotchas`)

## Java, C#, Swift and other runtimes

- **Java 25** — `java-25`: 2,141 core + desktop API pages from the official
  Javadoc, including `java.lang`, collections, concurrency, streams, I/O, NIO,
  net/http, time, security, SQL, AWT/Swing and accessibility.
- **C# / .NET** — `csharp-dotnet`: 24,712 sections from `dotnet/docs`
  (`docs/csharp`, `docs/standard`, `docs/core`, `docs/fundamentals`).
- **Swift** — `swift-book` (318 sections of the language guide) and
  `swift-stdlib` (1,210 DocC standard-library pages).
- **PowerShell** — `powershell`: 23,997 sections from the official
  `PowerShell-Docs` reference.
- **Fortran** — `fortran-gfortran`: 220 pages from the GCC gfortran manual.
- **COBOL** — `cobol-gnucobol`: 47 sections from the GnuCOBOL manual and
  programmer's guide.
- **Objective-C** — `objective-c-gnustep`: 649 sections from the GNUstep Base
  programming manual and API reference.
- **MATLAB** — official MathWorks docs are link-only (`matlab-links`); the
  `octave` pack (516 sections) is the open MATLAB-compatible reference.

## Quality packs

| Pack | Contents | Size |
| --- | --- | --- |
| `quality-core` | OWASP ASVS 5.0, Top 10 and Cheat Sheets; WCAG 2.2; WAI-ARIA APG; Google style guides; Rust API guidelines; Effective Go; web.dev performance; 12-Factor | 1,947 docs / 6.9 MB |
| `quality-web-design` | MDN accessibility guides + learning path; GOV.UK Design System components and patterns; web.dev accessibility and design courses | 2,901 docs / 4.8 MB |

Use `docs_search` with `scope quality-core` or `scope quality-web-design`.
`quality_report` cites these packs for security, accessibility and design
findings.

## Remaining limits

- **MATLAB official content** is link-only because MathWorks documentation is
  not redistributable. Use local MATLAB help or the installed Octave pack.
- **Objective-C official Apple docs** are not bundled; GNUstep Base/API is the
  open reference used here.
- **C# and Swift API coverage** follows the source repositories; refresh the
  importers when the upstream docs change.
- The catalog covers common languages and major frameworks, not every library;
  add new packs through the generic DevDocs/HTML/Markdown importers.

## Rebuild

```powershell
# core languages and frameworks
python tools/import_devdocs.py --core

# additional common languages
python tools/import_devdocs.py --slugs "rust,cpp,php,kotlin~1.9,dart~3,scala~3,r,perl~5.44,erlang~29,elixir~1.20,julia~1.13,lua~5.4,clojure~1.11,zig,nim,ocaml,crystal,haskell~9"

# Blender official + modules
python tools/import_blender_docs.py --download
python tools/import_blender_modules.py

# Java core + desktop API (official Javadoc crawl)
python tools/import_java_docs.py --workers 8

# C# / .NET and Swift from GitHub Markdown
python tools/import_markdown_docs.py --zip dotnet-docs.zip --pack-id csharp-dotnet --title "C# and .NET documentation" --source https://github.com/dotnet/docs --include "docs/csharp/" --include "docs/standard/" --include "docs/core/" --include "docs/fundamentals/"
python tools/import_markdown_docs.py --zip swift-book.zip --pack-id swift-book --title "The Swift Programming Language" --source https://github.com/swiftlang/swift-book --include "TSPL.docc/"
python tools/import_swift_stdlib.py --limit 1200

# PowerShell
python tools/import_markdown_docs.py --zip powershell-docs.zip --pack-id powershell --title "PowerShell reference" --source https://github.com/MicrosoftDocs/PowerShell-Docs --include "reference/"

# Fortran, Octave, Objective-C and COBOL
python tools/import_html_site.py --start "https://gcc.gnu.org/onlinedocs/gfortran/" --prefix "https://gcc.gnu.org/onlinedocs/gfortran/" --pack-id fortran-gfortran --title "GNU Fortran documentation" --max 220
python tools/import_html_site.py --start "https://docs.octave.org/latest/" --prefix "https://docs.octave.org/latest/" --pack-id octave --title "GNU Octave documentation" --max 600 --split-headings
python tools/import_html_site.py --start "https://www.gnustep.org/resources/documentation/Developer/Base/ProgrammingManual/index.html" --start "https://www.gnustep.org/resources/documentation/Developer/Base/Reference/index.html" --prefix "https://www.gnustep.org/resources/documentation/Developer/Base/" --pack-id objective-c-gnustep --title "GNUstep Objective-C and Base documentation" --max 600 --split-headings
python tools/import_html_site.py --start "https://gnucobol.sourceforge.io/doc/gnucobol.html" --start "https://gnucobol.sourceforge.io/HTML/gnucobpg.html" --prefix "https://gnucobol.sourceforge.io/" --pack-id cobol-gnucobol --title "GnuCOBOL documentation" --max 3 --split-headings

# MATLAB link-only
python tools/import_matlab_links.py

# quality packs: build the source packs, then merge them
python tools/merge_packs.py --out quality-core --title "Quality core" --packs quality-asvs quality-cheatsheets quality-google-style quality-rust-api quality-wcag quality-apg quality-effective-go quality-webdev quality-12factor quality-owasp-top10 --remove
python tools/import_html_site.py --start "https://developer.mozilla.org/en-US/docs/Web/Accessibility" --prefix "https://developer.mozilla.org/en-US/docs/Web/Accessibility/" --pack-id qwd-mdn --title "MDN accessibility" --max 160 --split-headings
python tools/import_html_site.py --start "https://developer.mozilla.org/en-US/docs/Learn_web_development/Core/Accessibility" --prefix "https://developer.mozilla.org/en-US/docs/Learn_web_development/Core/Accessibility/" --pack-id qwd-mdn-learn --title "MDN accessibility learning path" --max 60 --split-headings
python tools/import_html_site.py --start "https://design-system.service.gov.uk/components/" --prefix "https://design-system.service.gov.uk/components/" --pack-id qwd-govuk-components --title "GOV.UK Design System components" --max 120 --split-headings
python tools/import_html_site.py --start "https://design-system.service.gov.uk/patterns/" --prefix "https://design-system.service.gov.uk/patterns/" --pack-id qwd-govuk-patterns --title "GOV.UK Design System patterns" --max 160 --split-headings
python tools/import_html_site.py --start "https://web.dev/learn/accessibility" --start "https://web.dev/learn/design" --prefix "https://web.dev/learn/" --pack-id qwd-webdev --title "web.dev accessibility and design courses" --max 160 --split-headings
python tools/merge_packs.py --out quality-web-design --title "Quality web design" --packs qwd-mdn qwd-mdn-learn qwd-govuk-components qwd-govuk-patterns qwd-webdev --remove
```

A pack is `manifest.json` + `docs.jsonl`. The importer writes DevDocs pages as
clean text with source URLs and versions.

## Query examples

```text
pathlib.Path
fs.readFile
Vec::push
std::vector
PDO
data class
useState
models.Model
Object.bound_box
String
CompletableFuture
async await
LINQ
Optional
JFrame
Get-ChildItem
subroutine
PROCEDURE DIVISION
@interface
matrix
MATLAB
SQL injection
Focus Visible
accessible name
skip link
media queries
button component
```

Search is lexical BM25 with identifier splitting and title/path boosts. The
packs are read-only; web search remains the fallback for APIs not installed.
