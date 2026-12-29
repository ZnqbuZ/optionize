#!/usr/bin/env python3
"""Check native proc-macro error messages and source ranges.

Requires Python 3 and stable Rust. CARGO_TARGET_DIR is respected.
"""

import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent.parent
CASES = {
    "as_nest": ("`as` cannot be used with `nest`", "Child"),
    "deprecated_subject": ("use of deprecated field `Config::old`", "config.old"),
    "mapping_conflict": ("`subject` and `object` cannot be combined", "Config"),
    "deprecated_object": ("use of deprecated field `ConfigOptional::old`", "config.old"),
    "attrs_selector": ("attribute selectors accept only a path", "("),
    "attrs_missing_path": ("expected identifier", ","),
    "attrs_separator": ("expected `,`", "derive"),
    "attrs_literal": ("expected identifier", '"invalid"'),
    "attrs_mapping": ("`attrs` cannot be used when `object` is specified", "attrs"),
    "attrs_generated": ("cannot find derive macro `Missing`", "Missing"),
    "cfg_field": ("`skip` can only be combined with `default`", "skip"),
    "cfg_attribute": ("`skip` can only be combined with `default`", "skip"),
    "default_flatten": ("`default` cannot be used with `flatten`", "default"),
    "default_mutable": ("mismatched types", "mutable_default"),
    "default_value_type": ("mismatched types", '"localhost"'),
    "arguments_unknown": ("Unknown field: `unknown`", "unknown"),
    "option_unknown": ("Unknown field: `unknown`", "unknown"),
    "expect_unfulfilled": ("this lint expectation is unfulfilled", "non_snake_case"),
    "with_missing_as": ("`with` requires `as`", "with"),
    "with_closure_arity": ("closure is expected to take 1 argument, but it takes 2 arguments", "|seconds, extra|"),
    "marked_list": ("`marked` cannot be used when `object` is specified", "marked"),
    "default_partial": ("`default` cannot be used with `partial`", "default"),
    "struct_default_trait": ("the trait bound `Config: Default` is not satisfied", "default"),
    "struct_default_partial": ("`default` cannot be used with `partial`", "default"),
    "try_from_from": ("`try_from` cannot be combined with `from`", "try_from"),
    "try_into_forward": ("`try_into` would make downgrading fallible", "try_into"),
    "try_from_reverse": ("`try_from` would make downgrading fallible", "try_from"),
    "object_mutable": ("a borrowed object cannot be mutable", "mut"),
    "borrowed_load": ("mismatched types", "raw"),
    "as_missing_from": ("the trait bound `Seconds: From<Timeout>` is not satisfied", "[optionize(as = Seconds)]"),
    "try_from_missing": ("the trait bound `Port: TryFrom<Raw>` is not satisfied", "[optionize(as = Raw, with(try_from))]"),
    "downgrade_one_way": ("trait bound `u64: From<Duration>` was not satisfied", "downgrade"),
    "nullable_load": ("the method `load` exists for struct `Config`, but its trait bounds were not satisfied", "load"),
    "retain_incomparable": ("can't compare `Connection` with `Connection`", "current"),
    "upgrade_partial": ("`ConfigOptional` cannot be upgraded to `Config`", "patch"),
    "retain_unrelated": ("`ConfigOptional` cannot be compared with `u16`", "port"),
    "nest_unknown": ("the object of `Child` is unknown", "[optionize(nest)]"),
    "nest_reverse": ("`nest` requires the type of the field in the subject when `subject` is specified", "nest"),
    "default_missing_static": ("the trait bound `Name<'static>: Default` is not satisfied", "[optionize(default)]"),
    "trait_not_imported": ("trait `Upgrade` which provides `upgrade` is implemented but not in scope", "upgrade"),
    "skip_without_default": ("the trait bound `Connection: Default` is not satisfied", "[optionize(skip)]"),
}


def main():
    build = subprocess.run(
        ["cargo", "build", "--offline", "-p", "optionize", "--message-format=json"],
        cwd=ROOT, capture_output=True, text=True,
    )
    if build.returncode:
        raise RuntimeError(build.stderr + build.stdout)
    messages = [json.loads(line) for line in build.stdout.splitlines() if line.startswith("{")]
    artifacts = [
        (message["target"]["name"], Path(filename))
        for message in messages
        if message.get("reason") == "compiler-artifact"
        for filename in message["filenames"]
    ]
    library = next(path for name, path in artifacts if name == "optionize" and path.suffix == ".rlib")
    # Where Cargo leaves the dependencies depends on its version, so search every
    # directory it reports.
    directories = sorted({str(path.parent) for _, path in artifacts})
    search = [argument for path in directories for argument in ("-L", f"dependency={path}")]
    with tempfile.TemporaryDirectory(prefix="optionize-diagnostics-") as output:
        for name, (message, highlighted) in CASES.items():
            source = ROOT / "optionize" / "tests" / "ui" / f"{name}.rs"
            result = subprocess.run(
                [
                    "rustc", "--edition=2024", "--crate-type=lib",
                    "--emit=metadata", "--out-dir", output, "--error-format=json",
                    "--extern", f"patches={library}",
                    *search, str(source),
                ],
                capture_output=True, text=True,
            )
            diagnostics = [json.loads(line) for line in result.stderr.splitlines() if line.startswith("{")]
            errors = [item for item in diagnostics if item.get("level") == "error" and item.get("spans")]
            assert result.returncode and errors, result.stderr
            # Several places may have the same error, but none that follows from it.
            children = [child for error in errors for child in error["children"]]
            for error in errors:
                texts = [error["message"], *(child["message"] for child in error["children"])]
                assert any(message in text for text in texts), result.stderr
            # Hidden items must not be suggested.
            replacements = [span["suggested_replacement"] or "" for child in children for span in child["spans"]]
            assert not any("private" in text for text in replacements), result.stderr
            # One place, which may have several labels.
            [(file, start, end)] = {
                (span["file_name"], span["byte_start"], span["byte_end"])
                for span in errors[0]["spans"]
                if span["is_primary"]
            }
            assert Path(file).resolve() == source, result.stderr
            assert source.read_bytes()[start:end].decode() == highlighted, result.stderr
            print(f"{name}: message and source range match")


if __name__ == "__main__":
    main()
