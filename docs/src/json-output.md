# JSON output

Some utilities accept `--output-format=json` to print their output as JSON;
`--output-format=text` gives the regular output back, the last one wins.
This comes from the `json` cargo feature, on by default. To leave it out, build
with `--no-default-features --features feat_common_core,feat_diagnostics`
(plus `unix` or `windows` if you use those).

The keys are those of [jc](https://github.com/kellyjonbrazil/jc), so
`cmd --output-format=json` can replace `cmd | jc --cmd`. As with jc, an
option that adds or removes a column adds or removes a key. Unlike the text,
sizes are exact byte counts. The JSON is indented on a terminal and on one
line otherwise.

## `cksum`

An array with one object per file: `filename` and `hash`, or for the CRC,
BSD and SysV sums, `filename`, `checksum` and `blocks`.

```
$ cksum -a sha256 --untagged notes.txt --output-format=json
[{"filename":"notes.txt","hash":"8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4"}]
```

## `date`

An object with the date split in fields, or an array of them with `-f`.

```
$ TZ=Europe/Paris date -d '2024-07-14 08:15' --output-format=json
{"year":2024,"month":"Jul","month_num":7,"day":14,"weekday":"Sun","weekday_num":7,"hour":8,"hour_24":8,"minute":15,"second":0,"period":"AM","timezone":"CEST","utc_offset":"+0200","day_of_year":196,"week_of_year":28,"iso":"2024-07-14T08:15:00+02:00","epoch":1720937700,"epoch_utc":1720937700,"timezone_aware":true}
```

## `df`

An array with one object per row, the `--total` row included, with one key
per column: `filesystem`, `type`, `size`, `used`, `available`, `use_percent`,
`inodes`, `iused`, `ifree`, `iused_percent`, `file` and `mounted_on`.

```
$ df / --output-format=json
[{"filesystem":"/dev/sda2","size":1005441241088,"used":939699818496,"available":14592307200,"use_percent":99,"mounted_on":"/"}]
```

## `du`

An array with one `{"size", "name"}` object per line, the `-c` total
included as `"total"`. `size` is always in bytes (or inodes with `--inodes`),
whatever `-h`, `-k` or `-B` would print.

```
$ du -s src --output-format=json
[{"size":118784,"name":"src"}]
```

## `env` and `printenv`

An array with one `{"name", "value"}` object per variable.

```
$ env --output-format=json -i LANG=C
[{"name":"LANG","value":"C"}]
```

## `id`

An object with `uid`, `gid`, `euid` and `egid` (when they differ) as
`{"id", "name"}`, and `groups`, an array of them. With several users, an
array of objects.

```
$ id -g --output-format=json
{"gid":{"id":1000,"name":"alice"}}
```

## `ls`

An array with one object per listed entry: `filename`, plus, for a long
listing, `link_to`, `flags`, `links`, `owner`, `group`, `size`, `date` (as
printed) and `epoch`.

```
$ ls -l --output-format=json
[{"filename":"notes.txt","flags":"-rw-r--r--","links":1,"owner":"alice","group":"staff","size":42,"date":"Nov 19 18:27","epoch":1795109278}]
```

## `stat`

An array with one object per file, with the fields of the default output:
`file`, `link_to`, `size`, `blocks`, `io_blocks`, `type`, `device`, `inode`,
`links`, `access`, `flags`, `uid`, `user`, `gid`, `group`, and the access,
modify, change and birth times, as printed and as `*_epoch`.

```
$ stat /etc/hostname --output-format=json
[{"file":"/etc/hostname","size":6,"blocks":8,"io_blocks":4096,"type":"regular file","device":"8,2","inode":262259,"links":1,"access":"0644","flags":"-rw-r--r--","uid":0,"user":"root","gid":0,"group":"root","access_time":"2026-11-17 14:49:54.232433928 +0100","access_time_epoch":1794923394,...}]
```

## `uname`

An object with the printed fields: `kernel_name`, `node_name`,
`kernel_release`, `kernel_version`, `machine`, `processor`,
`hardware_platform` and `operating_system`.

```
$ uname -sm --output-format=json
{"kernel_name":"Linux","machine":"x86_64"}
```

## `uptime`

An object with `time`, `uptime`, `users`, `load_1m`, `load_5m`, `load_15m`,
and the time and uptime split in `time_hour`, ..., `uptime_total_seconds`.

```
$ uptime --output-format=json
{"time":"00:29:46","uptime":"8 days, 7:05","users":2,"load_1m":3.26,"load_5m":4.02,"load_15m":3.06,"time_hour":0,"time_minute":29,"time_second":46,"uptime_days":8,"uptime_hours":7,"uptime_minutes":5,"uptime_total_seconds":716751}
```

## `wc`

An array with one object per line, the total included (named `"total"`, not
translated): `filename`, `lines`, `words`, `characters` (`-m`), `bytes` and
`max_line_length`.

```
$ wc --output-format=json notes.txt
[{"filename":"notes.txt","lines":3,"words":12,"bytes":61}]
```

## `who`

An array with one object per line, with its columns: `user`,
`writeable_tty`, `tty`, `time`, `idle`, `pid` and `comment`.

```
$ who --output-format=json
[{"user":"alice","tty":"tty2","time":"2026-11-12 17:24","comment":"(:0)"}]
```
