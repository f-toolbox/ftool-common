# ftool-common

Shared byte-size, age, and date filter parsing for the
[f-toolbox](https://github.com/f-toolbox) command-line tools (`ffind`, `frm`).

Keeping this logic in one crate guarantees that `ffind` and `frm` accept the
same inputs, reject the same malformed values, and report the same errors.

## API

- `parse_size_bytes("10M")` → bytes, with 1024-based units (`B/C`, `K/KB/KiB`,
  `M/MB/MiB`, `G/GB/GiB`, `T/TB/TiB`).
- `SizeFilter::parse("+10M")`, `SizeFilter::parse("-500K")`, or an exact
  `SizeFilter::parse("1G")`, with `matches(actual_size)`.
- `parse_cutoff("30d", now)` → epoch cutoff; accepts plain seconds, ages
  (`s`, `m`, `h`, `d`, `w`, `mo`, `M`, `y`), and local dates
  (`YYYY-MM-DD`, optional `T`/space `HH:MM`).
- `TimeFilter::parse("-24h", now)` for signed `--changed`-style filters and
  `TimeFilter::parse_cutoff(...)` for `--newer-than` / `--older-than`.

All parsers are deterministic, perform no I/O, and return `ParseError`.

## License

MIT
