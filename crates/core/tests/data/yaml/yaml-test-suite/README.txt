yaml-test-suite data, vendored byte-exact.

Source:        https://github.com/yaml/yaml-test-suite
Release tag:   data-2022-01-17
Commit sha:    6e6c296ae9c9d2d5c4134b4b64d01b29ac19ff6f
Downloaded:    2026-11-23
License:       MIT (file LICENSE, copyright Ingy dot Net), taken from the repository's License file on the main branch
               because the data tag carries none.

Cases:         402 cases in 350 case directories. A directory with an in.yaml is one case (id "ID");
               a directory without one holds numbered subdirectories, each a case (id "ID/NN").
               Files per case: "===" (title), in.yaml, test.event; optional in.json, out.yaml,
               emit.yaml, error (marker: the input is invalid), lex.token (one case).
Files:         1887 case files plus LICENSE, README.txt and known-failures.txt.

Not vendored:  the "name/" and "tags/" directories of the tag. They hold only symbolic links (1500 of
               them) into the case directories, which do not survive a checkout on Windows and carry
               no data of their own.

Commands used (the downloaded data is untrusted: nothing from it is ever run; no script is kept here):

  git -c core.autocrlf=false -c core.symlinks=false clone --depth 1 -b data-2022-01-17 \
      https://github.com/yaml/yaml-test-suite <new empty directory under ~/.cache>
  # copy every top-level case directory (not name/, not tags/) into this directory with cp -r;
  # verify with cmp, or compare "git hash-object --no-filters <file>" against "git ls-files -s <file>";
  # delete the clone afterwards.

Byte exactness: tests/data/yaml/.gitattributes is "* -text", so no line-ending conversion applies. The
cases contain tabs, trailing spaces and missing final newlines (control characters such as CR and the
byte order mark appear as visible symbols); clone and copy with autocrlf disabled.

known-failures.txt: the cases the conformance harness does not yet pass, "id<TAB>reason<TAB>follow-up"
per line, "#" lines are comments. It lists only failing cases; there are none now, so it holds only
comment lines.
