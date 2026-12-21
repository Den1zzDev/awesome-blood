<div align="center">

<img src="assets/blood-mark.svg" alt="Blood" width="96">

# awesome-blood

A curated list of programs, libraries, tools and writing for [Blood](https://github.com/anomalyco/blood), a safe systems programming language from [Anomaly](https://anoma.ly) with zero `unsafe`, typed effects and capabilities, value semantics with no garbage collector, and an incremental, self-hosting compiler.

[Repository](https://github.com/anomalyco/blood) · [Website](https://blood-lang.org) · [Changelog](https://blood-lang.org/changelog) · [llms.txt](https://blood-lang.org/llms.txt)

<sub>The compiler and standard library aren't public yet. Until they are, Blood's own tools ship as binaries.</sub>

</div>

<!-- This file is generated from README.template.md and projects.json. -->
## Programs

### Command Line

<table>
<tr>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/bawk"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/bawk"><b>bawk</b></a><br>
<sub><code>v0.1.1</code> 10d ago</sub><br>
<sub>A POSIX awk with SIMD field scanning and a built-in lazy DFA regex engine, benchmarked against mawk and gawk.</sub>
</td>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/bdu"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/bdu"><b>bdu</b></a><br>
<sub><code>v0.1.1</code> 10d ago</sub><br>
<sub>A disk usage analyzer with an interactive streaming TUI and scriptable modes, including JSON and ncdu export, with totals that match du to the byte.</sub>
</td>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/bfd"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/bfd"><b>bfd</b></a><br>
<sub><code>v0.1.2</code> 10d ago</sub><br>
<sub>A parallel, drop-in replacement for fd that honours .gitignore, .ignore and .fdignore and supports fd&#x27;s file types, filters and exec.</sub>
</td>
</tr>
<tr>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/bgrep"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/bgrep"><b>bgrep</b></a><br>
<sub><code>v0.1.7</code> 10d ago</sub><br>
<sub>A drop-in ripgrep replacement with rg&#x27;s flags and --json output, PCRE-style lookaround and backreferences, and built-in .gz and .zst search, with no C or PCRE2.</sub>
</td>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/bjq"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/bjq"><b>bjq</b></a><br>
<sub><code>v0.1.1</code> 10d ago</sub><br>
<sub>A streaming jq with bindings, reduce and foreach, update operators, formatters and a pure-Blood regex engine, built for NDJSON.</sub>
</td>
</tr>
</table>

## Tooling

<table>
<tr>
<td align="center" valign="top" width="33%">
<a href="https://github.com/anomalyco/homebrew-tap"><img src="https://github.com/anomalyco.png?size=128" width="56" height="56" alt=""></a><br>
<a href="https://github.com/anomalyco/homebrew-tap"><b>Anomaly Homebrew tap</b></a><br>
<img src="assets/drops/drop-dark.png" height="44" align="middle" alt="15 stars"> <b>15</b><br>
<img src="https://raw.githubusercontent.com/neiii/awesome-blood/assets/charts/anomaly-homebrew-tap.png?v=aecd5547dd2d" height="32" alt="Commits per day over the last 28 days"><br>
<sub>Homebrew formulae for each Blood tool, plus blood-tools to install all five at once: brew install anomalyco/tap/blood-tools.</sub>
</td>
<td align="center" valign="top" width="33%">
<a href="https://github.com/RoiSoleil/eripgrep"><img src="https://github.com/RoiSoleil.png?size=128" width="56" height="56" alt=""></a><br>
<a href="https://github.com/RoiSoleil/eripgrep"><b>ERipGrep</b></a><br>
<img src="assets/drops/drop-dried.png" height="44" align="middle" alt="3 stars"> <b>3</b><br>
<img src="https://raw.githubusercontent.com/neiii/awesome-blood/assets/charts/eripgrep.png?v=f6055752c785" height="32" alt="Commits per day over the last 28 days"><br>
<sub>Eclipse search view backed by ripgrep or bgrep, with multiline and regex search, replace with preview and file filters. Auto mode prefers bgrep.</sub>
</td>
</tr>
</table>

## Articles

<table>
<tr>
<td align="center" valign="top" width="33%">
<a href="https://zenn.dev/soyukke/articles/blood-lang-bgrep-vs-kizu-kgrep"><img src="https://static.zenn.studio/images/icon.png" width="56" height="56" alt=""></a><br>
<a href="https://zenn.dev/soyukke/articles/blood-lang-bgrep-vs-kizu-kgrep"><b>Blood (bgrep) vs Kizu</b></a><br>
<sub>A Japanese walkthrough of Blood and bgrep that compares their design and measured performance with the author&#x27;s own self-hosted language, Kizu.</sub>
</td>
</tr>
</table>

## Resources

<table>
<tr>
<td align="center" valign="top" width="33%">
<a href="https://github.com/anomalyco/blood"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://github.com/anomalyco/blood"><b>Blood</b></a><br>
<img src="assets/drops/drop-bright.png" height="44" align="middle" alt="2.8k stars"> <b>2.8k</b><br>
<img src="https://raw.githubusercontent.com/neiii/awesome-blood/assets/charts/blood.png?v=694daad16450" height="32" alt="Commits per day over the last 28 days"><br>
<sub>The official repository and issue tracker. The compiler and standard library are published here when Blood is open-sourced.</sub>
</td>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/"><b>blood-lang.org</b></a><br>
<sub>The Blood website: language overview, the five tools with their benchmarks and installers, and docs as they land.</sub>
</td>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/changelog"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/changelog"><b>Changelog</b></a><br>
<sub>Release notes and checksums for every Blood tool, also published as a JSON feed.</sub>
</td>
</tr>
<tr>
<td align="center" valign="top" width="33%">
<a href="https://blood-lang.org/llms.txt"><img src="assets/blood-mark.svg" width="56" height="56" alt=""></a><br>
<a href="https://blood-lang.org/llms.txt"><b>llms.txt</b></a><br>
<sub>Every public Blood page as Markdown for coding agents, with llms-full.txt combining them into one file.</sub>
</td>
</tr>
</table>

<sub>Stars, by drop: dried under 10, dark 10+, red 100+, bright 1k+. Bars: commits per day over the last 28 days, oldest on the left; a droplet is a quiet day.</sub>

## Contributing

To add a project, edit [`projects.json`](projects.json) and open a pull request. `README.md` is generated.

Weekly discovery searches GitHub for `.blood` source, mentions of Blood and the `blood-lang` topic, and lists anything new in a [New Blood projects](https://github.com/neiii/awesome-blood/issues?q=is%3Aissue+is%3Aopen+label%3Anew-projects) issue. Tagging your repository with the `blood-lang` topic is the surest way to be found.

## License

The list is [CC0 1.0](LICENSE). The badge renderer and Blood's mark keep their own licenses; see [`NOTICE.md`](NOTICE.md).
