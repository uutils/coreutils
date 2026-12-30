// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use glob::glob;
use uutests::at_and_ucmd;
use uutests::new_ucmd;

/// Returns a string of numbers with the given range, each on a new line.
/// The upper bound is not included.
fn generate(from: u32, to: u32) -> String {
    (from..to).fold(String::new(), |acc, v| format!("{acc}{v}\n"))
}

#[test]
fn test_line_numbers_suppress_matched_final_empty() {
    // Repro for #7286
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--suppress-matched", "-", "2", "4", "6"]) // stdin, split at 2/4/6
        .pipe_in("1\n2\n3\n4\n5\n6\n")
        .succeeds()
        .stdout_only("2\n2\n2\n0\n");

    // Expect four files: xx00:"1\n", xx01:"3\n", xx02:"5\n", xx03:""
    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), "1\n");
    assert_eq!(at.read("xx01"), "3\n");
    assert_eq!(at.read("xx02"), "5\n");
    assert_eq!(at.read("xx03"), "");
}

#[test]
fn test_line_numbers_suppress_matched_final_empty_elided_with_z() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--suppress-matched", "-z", "-", "2", "4", "6"]) // elide empty
        .pipe_in("1\n2\n3\n4\n5\n6\n")
        .succeeds()
        .stdout_only("2\n2\n2\n");

    // Expect three files: xx00:"1\n", xx01:"3\n", xx02:"5\n"
    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "1\n");
    assert_eq!(at.read("xx01"), "3\n");
    assert_eq!(at.read("xx02"), "5\n");
}

#[test]
fn test_up_to_match_suppress_matched_final_empty() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--suppress-matched", "-", "2", "/a/"])
        .pipe_in("1\n2\n3\n4\na\n")
        .succeeds()
        .stdout_only("2\n4\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "1\n");
    assert_eq!(at.read("xx01"), "3\n4\n");
    assert_eq!(at.read("xx02"), "");
}

#[test]
fn test_up_to_match_offset_final_empty() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/a/+1"])
        .pipe_in("1\na\n")
        .succeeds()
        .stdout_only("4\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), "1\na\n");
    assert_eq!(at.read("xx01"), "");
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_stdin() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "10"])
        .pipe_in(generate(1, 51))
        .succeeds()
        .stdout_only("18\n123\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 51));
}

#[test]
fn test_binary_input_line_number() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("input", b"\xff\0\nhello\x80");

    ucmd.args(&["input", "2"]).succeeds().stdout_only("3\n6\n");

    assert_eq!(at.read_bytes("xx00"), b"\xff\0\n");
    assert_eq!(at.read_bytes("xx01"), b"hello\x80");
}

#[test]
fn test_binary_input_regex() {
    let input = b"\xff\0\nbefore\r\nmatch\xfe\r\nlast\x80";
    for (pattern, split) in [("/match/", 11), ("/match/+1", 19), ("/match/-1", 3)] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["-", pattern])
            .pipe_in(input)
            .succeeds()
            .stdout_only(format!("{split}\n{}\n", input.len() - split));

        assert_eq!(at.read_bytes("xx00"), &input[..split]);
        assert_eq!(at.read_bytes("xx01"), &input[split..]);
    }
}

#[test]
fn test_regex_does_not_ignore_carriage_return() {
    for (pattern, stdout) in [("/^---$/", "9\n"), ("/^---$/-1", "9\n"), ("%^---$%", "")] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["-", pattern])
            .pipe_in("x\n---\r\ny\n")
            .fails_with_code(1)
            .stdout_is(stdout)
            .stderr_is(format!("csplit: '{pattern}': match not found\n"));

        assert!(!at.file_exists("xx00"));
    }
}

#[test]
fn test_regex_matches_carriage_return() {
    let input = "x\n---\r\ny\n";
    for (pattern, split) in [("/^---.$/", 2), ("/^y$/-1", 2), ("/^---.$/+1", 7)] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["-", pattern])
            .pipe_in(input)
            .succeeds()
            .stdout_only(format!("{split}\n{}\n", input.len() - split));

        assert_eq!(at.read("xx00"), &input[..split]);
        assert_eq!(at.read("xx01"), &input[split..]);
    }
}

#[test]
fn test_binary_input_skip_regex() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "%match%"])
        .pipe_in(b"\xff\0\nmatch\xfe\nlast\x80")
        .succeeds()
        .stdout_only("12\n");

    assert_eq!(at.read_bytes("xx00"), b"match\xfe\nlast\x80");
    assert!(!at.file_exists("xx01"));
}

#[test]
fn test_up_to_line() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10"])
        .succeeds()
        .stdout_only("18\n123\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 51));
}

#[test]
fn test_up_to_line_repeat_twice() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "{2}"])
        .succeeds()
        .stdout_only("18\n30\n30\n63\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 20));
    assert_eq!(at.read("xx02"), generate(20, 30));
    assert_eq!(at.read("xx03"), generate(30, 51));
}

#[test]
fn test_up_to_line_sequence() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "25"])
        .succeeds()
        .stdout_only("18\n45\n78\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 25));
    assert_eq!(at.read("xx02"), generate(25, 51));
}

#[test]
fn test_up_to_line_with_non_ascii_repeat() {
    // we use a different error message than GNU
    new_ucmd!()
        .args(&["numbers50.txt", "10", "{𝟚}"])
        .fails()
        .stderr_contains("invalid pattern");
}

#[test]
fn test_up_to_match() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/"])
        .succeeds()
        .stdout_only("16\n125\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 9));
    assert_eq!(at.read("xx01"), generate(9, 51));
}

#[test]
fn test_up_to_match_repeat_twice() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/", "{2}"])
        .succeeds()
        .stdout_only("16\n29\n30\n66\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), generate(1, 9));
    assert_eq!(at.read("xx01"), generate(9, 19));
    assert_eq!(at.read("xx02"), generate(19, 29));
    assert_eq!(at.read("xx03"), generate(29, 51));
}

#[test]
fn test_up_to_match_sequence() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/", "/5$/"])
        .succeeds()
        .stdout_only("16\n17\n108\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 9));
    assert_eq!(at.read("xx01"), generate(9, 15));
    assert_eq!(at.read("xx02"), generate(15, 51));
}

#[test]
fn test_up_to_match_offset() {
    for offset in ["3", "+3"] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["numbers50.txt", &format!("/9$/{offset}")])
            .succeeds()
            .stdout_only("24\n117\n");

        let count = glob(&at.plus_as_string("xx*"))
            .expect("there should be splits created")
            .count();
        assert_eq!(count, 2);
        assert_eq!(at.read("xx00"), generate(1, 12));
        assert_eq!(at.read("xx01"), generate(12, 51));
        at.remove("xx00");
        at.remove("xx01");
    }
}

#[test]
fn test_up_to_match_offset_repeat_twice() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/+3", "{2}"])
        .succeeds()
        .stdout_only("24\n30\n30\n57\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), generate(1, 12));
    assert_eq!(at.read("xx01"), generate(12, 22));
    assert_eq!(at.read("xx02"), generate(22, 32));
    assert_eq!(at.read("xx03"), generate(32, 51));
}

#[test]
fn test_up_to_match_non_ascii_offset() {
    // we use a different error message than GNU
    new_ucmd!()
        .args(&["numbers50.txt", "/9$/𝟚"])
        .fails()
        .stderr_contains("invalid pattern");
}

#[test]
fn test_up_to_match_negative_offset() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/-3"])
        .succeeds()
        .stdout_only("10\n131\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 6));
    assert_eq!(at.read("xx01"), generate(6, 51));
}

#[test]
fn test_up_to_match_negative_offset_before_split_start() {
    // The target line (match minus the offset) may not precede the start of the
    // current split.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/3$/-3"])
        .fails()
        .stdout_is("0\n")
        .stderr_is("csplit: '/3$/-3': line number out of range\n");

    assert_eq!(
        glob(&at.plus_as_string("xx*"))
            .expect("there should be no splits created")
            .count(),
        0
    );
}

#[test]
fn test_up_to_match_negative_offset_at_split_start() {
    // The target line is exactly the first line of the current split: an empty
    // split, not an error.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/3$/-2"])
        .succeeds()
        .stdout_only("0\n141\n");

    assert_eq!(at.read("xx00"), "");
    assert_eq!(at.read("xx01"), generate(1, 51));
}

#[test]
fn test_up_to_match_negative_offset_before_second_split_start() {
    // The bound is the start of the current split, not the start of the input.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/10$/", "/12$/-3"])
        .fails()
        .stdout_is("18\n0\n")
        .stderr_is("csplit: '/12$/-3': line number out of range\n");

    assert_eq!(
        glob(&at.plus_as_string("xx*"))
            .expect("there should be no splits created")
            .count(),
        0
    );
}

#[test]
fn test_up_to_match_negative_offset_at_second_split_start() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/10$/", "/12$/-2"])
        .succeeds()
        .stdout_only("18\n0\n123\n");

    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(10, 51));
}

#[test]
fn test_up_to_match_negative_offset_before_split_start_suppress_matched() {
    // The matched line is dropped, so the second split starts one line later.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--suppress-matched", "numbers50.txt", "/10$/", "/12$/-2"])
        .fails()
        .stdout_is("18\n0\n")
        .stderr_is("csplit: '/12$/-2': line number out of range\n");

    assert_eq!(
        glob(&at.plus_as_string("xx*"))
            .expect("there should be no splits created")
            .count(),
        0
    );
}

#[test]
fn test_up_to_match_negative_offset_at_split_start_suppress_matched() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--suppress-matched", "numbers50.txt", "/10$/", "/12$/-1"])
        .succeeds()
        .stdout_only("18\n0\n117\n");

    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(12, 51));
}

#[test]
fn test_up_to_match_negative_offset_before_split_start_keep_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-k", "numbers50.txt", "/3$/-3"])
        .fails()
        .stdout_is("0\n")
        .stderr_is("csplit: '/3$/-3': line number out of range\n");

    assert_eq!(at.read("xx00"), "");
}

#[test]
fn test_skip_to_match_negative_offset_before_split_start() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%3$%-3"])
        .fails()
        .stderr_is("csplit: '%3$%-3': line number out of range\n");

    assert_eq!(
        glob(&at.plus_as_string("xx*"))
            .expect("there should be no splits created")
            .count(),
        0
    );
}

#[test]
fn test_up_to_match_negative_offset_min_i32() {
    new_ucmd!()
        .args(&["numbers50.txt", "/45/-2147483648"])
        .fails()
        .stderr_is("csplit: '/45/-2147483648': line number out of range\n");
}

#[test]
fn test_skip_to_match_negative_offset_min_i32() {
    new_ucmd!()
        .args(&["numbers50.txt", "%45%-2147483648"])
        .fails()
        .stderr_is("csplit: '%45%-2147483648': line number out of range\n");
}

#[test]
fn test_up_to_match_negative_offset_repeat_twice() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/-3", "{2}"])
        .succeeds()
        .stdout_only("10\n26\n30\n75\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), generate(1, 6));
    assert_eq!(at.read("xx01"), generate(6, 16));
    assert_eq!(at.read("xx02"), generate(16, 26));
    assert_eq!(at.read("xx03"), generate(26, 51));
}

#[test]
fn test_up_to_match_repeat_always() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/", "{*}"])
        .succeeds()
        .stdout_only("16\n29\n30\n30\n30\n6\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 6);
    assert_eq!(at.read("xx00"), generate(1, 9));
    assert_eq!(at.read("xx01"), generate(9, 19));
    assert_eq!(at.read("xx02"), generate(19, 29));
    assert_eq!(at.read("xx03"), generate(29, 39));
    assert_eq!(at.read("xx04"), generate(39, 49));
    assert_eq!(at.read("xx05"), generate(49, 51));
}

#[test]
fn test_up_to_match_repeat_over() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/", "{50}"])
        .fails()
        .stdout_is("16\n29\n30\n30\n30\n6\n")
        .stderr_is("csplit: '/9$/': match not found on repetition 5\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/9$/", "{50}", "-k"])
        .fails()
        .stdout_is("16\n29\n30\n30\n30\n6\n")
        .stderr_is("csplit: '/9$/': match not found on repetition 5\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 6);
    assert_eq!(at.read("xx00"), generate(1, 9));
    assert_eq!(at.read("xx01"), generate(9, 19));
    assert_eq!(at.read("xx02"), generate(19, 29));
    assert_eq!(at.read("xx03"), generate(29, 39));
    assert_eq!(at.read("xx04"), generate(39, 49));
    assert_eq!(at.read("xx05"), generate(49, 51));
}

#[test]
fn test_skip_to_match() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%23%"])
        .succeeds()
        .stdout_only("84\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(23, 51));
}

#[test]
fn test_skip_to_match_sequence1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%0$%", "%^4%"])
        .succeeds()
        .stdout_only("33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(40, 51));
}

#[test]
fn test_skip_to_match_sequence2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%0$%", "{1}", "%^4%"])
        .succeeds()
        .stdout_only("33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(40, 51));
}

#[test]
fn test_skip_to_match_sequence3() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%0$%", "{1}", "/^4/"])
        .succeeds()
        .stdout_only("60\n33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(20, 40));
    assert_eq!(at.read("xx01"), generate(40, 51));
}

#[test]
fn test_skip_to_match_sequence4() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%0$%", "/^4/"])
        .succeeds()
        .stdout_only("90\n33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(10, 40));
    assert_eq!(at.read("xx01"), generate(40, 51));
}

#[test]
fn test_skip_to_match_offset() {
    for offset in ["3", "+3"] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["numbers50.txt", &format!("%23%{offset}")])
            .succeeds()
            .stdout_only("75\n");

        let count = glob(&at.plus_as_string("xx*"))
            .expect("there should be splits created")
            .count();
        assert_eq!(count, 1);
        assert_eq!(at.read("xx00"), generate(26, 51));
        at.remove("xx00");
    }
}

#[test]
fn test_skip_to_match_offset_suppress_empty() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-z", "-", "%a%1"])
        .pipe_in("a\n")
        .succeeds()
        .no_output();
    assert!(!at.file_exists("xx00"));
}

#[test]
fn test_skip_to_match_negative_offset() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%23%-3"])
        .succeeds()
        .stdout_only("93\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(20, 51));
}

#[test]
fn test_skip_to_match_repeat_always() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%0$%", "{*}"])
        .succeeds()
        .no_stdout();

    let count = glob(&at.plus_as_string("xx*")).unwrap().count();
    assert_eq!(count, 0);
}

#[test]
fn test_mix() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "13", "%25%", "/0$/"])
        .succeeds()
        .stdout_only("27\n15\n63\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 13));
    assert_eq!(at.read("xx01"), generate(25, 30));
    assert_eq!(at.read("xx02"), generate(30, 51));
}

#[test]
fn test_option_keep() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-k", "numbers50.txt", "/20/", "/nope/"])
        .fails()
        .stderr_is("csplit: '/nope/': match not found\n")
        .stdout_is("48\n93\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 20));
    assert_eq!(at.read("xx01"), generate(20, 51));
}

#[test]
fn test_option_quiet() {
    for arg in ["-q", "--quiet", "-s", "--silent"] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&[arg, "numbers50.txt", "13", "%25%", "/0$/"])
            .succeeds()
            .no_stdout();

        let count = glob(&at.plus_as_string("xx*"))
            .expect("there should be splits created")
            .count();
        assert_eq!(count, 3);
        assert_eq!(at.read("xx00"), generate(1, 13));
        assert_eq!(at.read("xx01"), generate(25, 30));
        assert_eq!(at.read("xx02"), generate(30, 51));
        at.remove("xx00");
        at.remove("xx01");
        at.remove("xx02");
    }
}

#[test]
fn test_option_prefix() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--prefix", "dog", "numbers50.txt", "13", "%25%", "/0$/"])
        .succeeds()
        .stdout_only("27\n15\n63\n");

    let count = glob(&at.plus_as_string("dog*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("dog00"), generate(1, 13));
    assert_eq!(at.read("dog01"), generate(25, 30));
    assert_eq!(at.read("dog02"), generate(30, 51));
}

#[test]
fn test_negative_offset_at_start() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/a/-1", "{*}"])
        .pipe_in("\na\n")
        .succeeds()
        .stdout_only("0\n3\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), "");
    assert_eq!(at.read("xx01"), "\na\n");
}

#[test]
fn test_up_to_match_option_suppress_matched() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "/0$/", "{*}"])
        .succeeds()
        .stdout_only("18\n27\n27\n27\n27\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 6);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(11, 20));
    assert_eq!(at.read("xx02"), generate(21, 30));
    assert_eq!(at.read("xx03"), generate(31, 40));
    assert_eq!(at.read("xx04"), generate(41, 50));
    assert_eq!(at.read("xx05"), "");
}

#[test]
fn test_up_to_match_offset_option_suppress_matched() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "/10/+4"])
        .succeeds()
        .stdout_only("30\n108\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 14));
    assert_eq!(at.read("xx01"), generate(15, 51));
}

#[test]
fn test_up_to_match_negative_offset_option_suppress_matched() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "/10/-4"])
        .succeeds()
        .stdout_only("10\n129\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 6));
    assert_eq!(at.read("xx01"), generate(7, 51));
}

#[test]
fn test_up_to_line_option_suppress_matched() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "10"])
        .succeeds()
        .stdout_only("18\n120\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(11, 51));
}

#[test]
fn test_skip_to_match_option_suppress_matched() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "%0$%"])
        .succeeds()
        .stdout_only("120\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(11, 51));
}

#[test]
fn test_suppress_line_number_before_current_position() {
    for line_number in ["5", "10", "11"] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["numbers50.txt", "--suppress-matched", "/10$/", line_number])
            .succeeds()
            .stdout_only("18\n0\n117\n");

        assert_eq!(at.read("xx00"), generate(1, 10));
        assert_eq!(at.read("xx01"), "");
        assert_eq!(at.read("xx02"), generate(12, 51));
    }
}

#[test]
fn test_up_to_line_one_past_end_suppress_matched() {
    // There is no line 51 to suppress, so the split is complete.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "51"])
        .succeeds()
        .stdout_only("141\n0\n");
    assert_eq!(at.read("xx00"), generate(1, 51));
    assert_eq!(at.read("xx01"), "");

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "17", "{2}"])
        .succeeds()
        .stdout_only("39\n48\n48\n0\n");
    assert_eq!(at.read("xx02"), generate(35, 51));
    assert_eq!(at.read("xx03"), "");

    new_ucmd!()
        .args(&["numbers50.txt", "-k", "--suppress-matched", "17", "{*}"])
        .fails()
        .stdout_is("39\n48\n48\n0\n")
        .stderr_is("csplit: '17': line number out of range on repetition 3\n");

    // Line 50 was already suppressed, so there is nothing left for line 51.
    new_ucmd!()
        .args(&["numbers50.txt", "--suppress-matched", "50", "51"])
        .fails()
        .stdout_is("138\n0\n")
        .stderr_is("csplit: '51': line number out of range\n");
}

#[test]
fn test_option_elide_empty_file1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "--suppress-matched", "-z", "/0$/", "{*}"])
        .succeeds()
        .stdout_only("18\n27\n27\n27\n27\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 5);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(11, 20));
    assert_eq!(at.read("xx02"), generate(21, 30));
    assert_eq!(at.read("xx03"), generate(31, 40));
    assert_eq!(at.read("xx04"), generate(41, 50));
}

#[test]
fn test_option_elide_empty_file2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "-z", "/a/-1", "{*}"])
        .pipe_in("\na\n")
        .succeeds()
        .stdout_only("3\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), "\na\n");
}

#[test]
fn test_up_to_match_context_overflow() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/45/+10"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/45/+10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.args(&["numbers50.txt", "/45/+10", "-k"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/45/+10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(1, 51));
}

#[test]
fn test_skip_to_match_context_underflow() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%5%-10"])
        .fails()
        .stderr_only("csplit: '%5%-10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%5%-10", "-k"])
        .fails()
        .stderr_only("csplit: '%5%-10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_match_context_overflow() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%45%+10"])
        .fails()
        .stderr_is("csplit: '%45%+10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%45%+10", "-k"])
        .fails()
        .stderr_only("csplit: '%45%+10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_up_to_no_match1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/4/", "/nope/"])
        .fails()
        .stdout_is("6\n135\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/4/", "/nope/", "-k"])
        .fails()
        .stdout_is("6\n135\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 4));
    assert_eq!(at.read("xx01"), generate(4, 51));
}

#[test]
fn test_up_to_no_match2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/4/", "/nope/", "{50}"])
        .fails()
        .stdout_is("6\n135\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/4/", "/nope/", "{50}", "-k"])
        .fails()
        .stdout_is("6\n135\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 4));
    assert_eq!(at.read("xx01"), generate(4, 51));
}

#[test]
fn test_up_to_no_match3() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/0$/", "{50}"])
        .fails()
        .stdout_is("18\n30\n30\n30\n30\n3\n")
        .stderr_is("csplit: '/0$/': match not found on repetition 5\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/0$/", "{50}", "-k"])
        .fails()
        .stdout_is("18\n30\n30\n30\n30\n3\n")
        .stderr_is("csplit: '/0$/': match not found on repetition 5\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 6);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 20));
    assert_eq!(at.read("xx02"), generate(20, 30));
    assert_eq!(at.read("xx03"), generate(30, 40));
    assert_eq!(at.read("xx04"), generate(40, 50));
    assert_eq!(at.read("xx05"), "50\n");
}

#[test]
fn test_up_to_no_match4() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/", "/4/"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/", "/4/", "-k"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(1, 51));
}

#[test]
fn test_up_to_no_match5() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/", "{*}"])
        .succeeds()
        .stdout_only("141\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(1, 51));
}

#[test]
fn test_up_to_no_match6() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/-5"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/-5': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/-5", "-k"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/-5': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(1, 51));
}

#[test]
fn test_up_to_no_match7() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/+5"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/+5': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/+5", "-k"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/+5': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(1, 51));
}

#[test]
fn test_skip_to_no_match1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%"])
        .fails()
        .stderr_only("csplit: '%nope%': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_no_match2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%", "{50}"])
        .fails()
        .stderr_only("csplit: '%nope%': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_no_match3() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%0$%", "{50}"])
        .fails()
        .stderr_only("csplit: '%0$%': match not found on repetition 5\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_no_match4() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%", "/4/"])
        .fails()
        .stderr_only("csplit: '%nope%': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_no_match5() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%", "{*}"])
        .succeeds()
        .no_output();

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_no_match6() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%-5"])
        .fails()
        .stderr_only("csplit: '%nope%-5': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_no_match7() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%+5"])
        .fails()
        .stderr_only("csplit: '%nope%+5': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_no_match() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "%nope%"])
        .fails()
        .stderr_only("csplit: '%nope%': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/nope/"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '/nope/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_too_small_line_num() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/", "10", "/40/"])
        .succeeds()
        .stdout_only("48\n0\n60\n33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), generate(1, 20));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(20, 40));
    assert_eq!(at.read("xx03"), generate(40, 51));
}

#[test]
fn test_too_small_line_num_equal() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/", "20"])
        .succeeds()
        .stdout_only("48\n0\n93\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 20));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(20, 51));
}

#[test]
fn test_too_small_line_num_elided() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "-z", "/20/", "10", "/40/"])
        .succeeds()
        .stdout_only("48\n60\n33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 20));
    assert_eq!(at.read("xx01"), generate(20, 40));
    assert_eq!(at.read("xx02"), generate(40, 51));
}

#[test]
fn test_too_small_line_num_negative_offset() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/-5", "10", "/40/"])
        .succeeds()
        .stdout_only("33\n0\n75\n33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), generate(1, 15));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(15, 40));
    assert_eq!(at.read("xx03"), generate(40, 51));
}

#[test]
fn test_too_small_line_num_twice() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/", "10", "15", "/40/"])
        .succeeds()
        .stdout_only("48\n0\n0\n60\n33\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 5);
    assert_eq!(at.read("xx00"), generate(1, 20));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "");
    assert_eq!(at.read("xx03"), generate(20, 40));
    assert_eq!(at.read("xx04"), generate(40, 51));
}

#[test]
fn test_too_small_line_num_repeat() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/", "10", "{*}"])
        .fails()
        .stderr_is("csplit: '10': line number out of range on repetition 5\n")
        .stdout_is("48\n0\n0\n30\n30\n30\n3\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/", "10", "{*}", "-k"])
        .fails()
        .stderr_is("csplit: '10': line number out of range on repetition 5\n")
        .stdout_is("48\n0\n0\n30\n30\n30\n3\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 7);
    assert_eq!(at.read("xx00"), generate(1, 20));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "");
    assert_eq!(at.read("xx03"), generate(20, 30));
    assert_eq!(at.read("xx04"), generate(30, 40));
    assert_eq!(at.read("xx05"), generate(40, 50));
    assert_eq!(at.read("xx06"), "50\n");
}

#[test]
fn test_line_num_out_of_range1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "100"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '100': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "100", "-k"])
        .fails()
        .stdout_is("141\n")
        .stderr_is("csplit: '100': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), generate(1, 51));
}

#[test]
fn test_line_num_out_of_range2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "100"])
        .fails()
        .stdout_is("18\n123\n")
        .stderr_is("csplit: '100': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "100", "-k"])
        .fails()
        .stdout_is("18\n123\n")
        .stderr_is("csplit: '100': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 51));
}

#[test]
fn test_line_num_out_of_range3() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "40", "{2}"])
        .fails()
        .stdout_is("108\n33\n")
        .stderr_is("csplit: '40': line number out of range on repetition 1\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "40", "{2}", "-k"])
        .fails()
        .stdout_is("108\n33\n")
        .stderr_is("csplit: '40': line number out of range on repetition 1\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 40));
    assert_eq!(at.read("xx01"), generate(40, 51));
}

#[test]
fn test_line_num_out_of_range4() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "40", "{*}"])
        .fails()
        .stdout_is("108\n33\n")
        .stderr_is("csplit: '40': line number out of range on repetition 1\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "40", "{*}", "-k"])
        .fails()
        .stdout_is("108\n33\n")
        .stderr_is("csplit: '40': line number out of range on repetition 1\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 40));
    assert_eq!(at.read("xx01"), generate(40, 51));
}

#[test]
fn test_skip_to_match_negative_offset_before_a_match() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/-10", "/15/"])
        .fails()
        .stdout_is("18\n123\n")
        .stderr_is("csplit: '/15/': match not found\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_skip_to_match_negative_offset_before_a_line_num() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/-10", "15"])
        .succeeds()
        .stdout_only("18\n15\n108\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 15));
    assert_eq!(at.read("xx02"), generate(15, 51));
}

#[test]
fn test_corner_case1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/10/", "11"])
        .succeeds()
        .stdout_only("18\n3\n120\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "10\n");
    assert_eq!(at.read("xx02"), generate(11, 51));
}

#[test]
fn test_corner_case2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/10/-5", "/10/"])
        .fails()
        .stderr_is("csplit: '/10/': match not found\n")
        .stdout_is("8\n133\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_corner_case3() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/15/-3", "14", "/15/"])
        .fails()
        .stderr_is("csplit: '/15/': match not found\n")
        .stdout_is("24\n6\n111\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);
}

#[test]
fn test_corner_case4() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/20/-10", "/30/-4"])
        .succeeds()
        .stdout_only("18\n48\n75\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 26));
    assert_eq!(at.read("xx02"), generate(26, 51));
}

#[test]
fn test_up_to_match_context_underflow() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/5/-10"])
        .fails()
        .stdout_is("0\n")
        .stderr_is("csplit: '/5/-10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/5/-10", "-k"])
        .fails()
        .stdout_is("0\n")
        .stderr_is("csplit: '/5/-10': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("counting splits")
        .count();
    assert_eq!(count, 1);
    assert_eq!(at.read("xx00"), "");
}

// the offset is out of range because of the first pattern
#[test]
fn test_line_num_range_with_up_to_match1() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "/12/-5"])
        .fails()
        .stderr_is("csplit: '/12/-5': line number out of range\n")
        .stdout_is("18\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "/12/-5", "-k"])
        .fails()
        .stderr_is("csplit: '/12/-5': line number out of range\n")
        .stdout_is("18\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "");
}

// the offset is out of range because more lines are needed than physically available
#[test]
fn test_line_num_range_with_up_to_match2() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "/12/-15"])
        .fails()
        .stderr_is("csplit: '/12/-15': line number out of range\n")
        .stdout_is("18\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 0);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "/12/-15", "-k"])
        .fails()
        .stderr_is("csplit: '/12/-15': line number out of range\n")
        .stdout_is("18\n0\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "");
}

#[test]
fn test_number_then_up_to_match_on_pending_line() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "/10/", "-k"])
        .succeeds()
        .stdout_only("18\n0\n123\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(10, 51));

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "/10/", "10"])
        .succeeds()
        .stdout_only("18\n0\n123\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), generate(10, 51));
}

#[test]
fn precision_format() {
    for f in ["%#6.3x", "%0#6.3x"] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(&["numbers50.txt", "10", "--suffix-format", f])
            .succeeds()
            .stdout_only("18\n123\n");

        let count = glob(&at.plus_as_string("xx*"))
            .expect("there should be splits created")
            .count();
        assert_eq!(count, 2);
        assert_eq!(at.read("xx   000"), generate(1, 10));
        assert_eq!(at.read("xx 0x001"), generate(10, 51));
    }
}

#[test]
fn suffix_format_hyphen_leading_as_separate_arg() {
    // A hyphen-leading suffix format passed as its own argument (not
    // attached with `-b-%02d`/`=`) must not be mistaken for a new,
    // unrecognized flag.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "--suffix-format", "-%02d"])
        .succeeds()
        .stdout_only("18\n123\n");

    assert_eq!(at.read("xx-00"), generate(1, 10));
    assert_eq!(at.read("xx-01"), generate(10, 51));
}

#[test]
fn zero_precision_format() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["numbers50.txt", "10", "--suffix-format", "%.0d"])
        .succeeds()
        .stdout_only("18\n123\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx"), generate(1, 10));
    assert_eq!(at.read("xx1"), generate(10, 51));
}

#[test]
fn zero_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("in");
    ucmd.args(&["in", "0"])
        .fails()
        .stderr_contains("0: line number must be greater");
}

#[test]
fn no_such_file() {
    new_ucmd!()
        .args(&["in", "0"])
        .fails()
        .stderr_contains("cannot open 'in' for reading: No such file or directory");
}

#[test]
fn repeat_everything() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&[
        "numbers50.txt",
        "--suppress-matched",
        "--suppress-matched",
        "-kzsn", // spell-checker:disable-line
        "2",
        "-szkn3", // spell-checker:disable-line
        "-b",
        "%03d",
        "-b%03x",
        "-f",
        "xxy_",
        "-fxxz_", // spell-checker:disable-line
        "/13/",
        "9",
        "{5}",
    ])
    .fails_with_code(1)
    .no_stdout()
    .stderr_only("csplit: '9': line number out of range on repetition 5\n");
    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be some splits created")
        .count();
    assert_eq!(count, 6);
    assert_eq!(at.read("xxz_000"), generate(1, 12 + 1));
    assert_eq!(at.read("xxz_001"), generate(15, 17 + 1));
    assert_eq!(at.read("xxz_002"), generate(19, 26 + 1));
    assert_eq!(at.read("xxz_003"), generate(28, 35 + 1));
    assert_eq!(at.read("xxz_004"), generate(37, 44 + 1));
    assert_eq!(at.read("xxz_005"), generate(46, 50 + 1));
}

#[cfg(unix)]
#[test]
fn test_named_pipe_input_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    let mut fifo_writer =
        create_named_pipe_with_writer(&at.plus_as_string("fifo"), &generate(1, 51));

    let result = ucmd.args(&["fifo", "10"]).succeeds();
    fifo_writer.kill().unwrap();
    fifo_writer.wait().unwrap();
    result.stdout_only("18\n123\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), generate(1, 10));
    assert_eq!(at.read("xx01"), generate(10, 51));
}

#[cfg(unix)]
fn create_named_pipe_with_writer(path: &str, data: &str) -> std::process::Child {
    // spell-checker:ignore IRWXU
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::S_IRWXU).unwrap();
    std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("printf '{data}' > {path}"))
        .spawn()
        .unwrap()
}

#[test]
fn test_directory_input_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("test_directory");

    // The split that was in progress is still reported, as GNU does.
    #[cfg(unix)]
    ucmd.args(&["test_directory", "1"])
        .fails_with_code(1)
        .stdout_is("0\n")
        .stderr_is("csplit: read error: Is a directory\n");
    #[cfg(windows)]
    ucmd.args(&["test_directory", "1"])
        .fails_with_code(1)
        .stderr_only("csplit: cannot open 'test_directory' for reading: Permission denied\n");
}

#[test]
fn test_stdin_no_trailing_newline() {
    new_ucmd!()
        .args(&["-", "2"])
        .pipe_in("a\nb\nc\nd")
        .succeeds()
        .stdout_only("2\n5\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_csplit_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"line1\nline2\nline3\nline4\nline5\n").unwrap();

    ucmd.arg(&filename).arg("3").succeeds();
}

/// Test write error detection using /dev/full
#[test]
#[cfg(target_os = "linux")]
fn test_write_error_dev_full() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("/dev/full", "xx01");

    ucmd.args(&["-", "2"])
        .pipe_in("1\n2\n")
        .fails_with_code(1)
        .stderr_contains("xx01: No space left on device");

    // Files cleaned up by default
    assert!(!at.file_exists("xx00"));
}

/// Test write error with -k keeps files
#[test]
#[cfg(target_os = "linux")]
fn test_write_error_dev_full_keep_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("/dev/full", "xx01");

    ucmd.args(&["-k", "-", "2"])
        .pipe_in("1\n2\n")
        .fails_with_code(1)
        .stderr_contains("xx01: No space left on device");

    assert!(at.file_exists("xx00"));
    assert_eq!(at.read("xx00"), "1\n");
}

/// Test that a failed split-file creation reports the filename.
#[test]
#[cfg(unix)]
fn test_create_error_reports_filename() {
    // Root can open a mode-000 file for writing, so File::create would not fail.
    if rustix::process::geteuid().is_root() {
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input", "a\nb\nc\n");
    // Pre-create the first split with no write permission so File::create fails.
    at.touch("xx00");
    at.set_mode("xx00", 0o000);

    ucmd.args(&["input", "2"])
        .fails()
        .stderr_is("csplit: xx00: Permission denied\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_csplit_dev_full_stdout() {
    use std::fs::OpenOptions;

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    new_ucmd!()
        .args(&["/etc/hosts", "1"])
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is("csplit: No space left on device\n");
}

#[test]
fn test_empty_regex_matches_every_line() {
    // An empty regex between the delimiters is valid and matches at once, so
    // the split happens before the very first line.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("letters", "delta\necho\nfoxtrot\n");

    ucmd.args(&["letters", "//"])
        .succeeds()
        .stdout_only("0\n19\n");
    assert_eq!(at.read("xx00"), "");
    assert_eq!(at.read("xx01"), "delta\necho\nfoxtrot\n");
}

#[test]
fn test_empty_skip_to_regex_is_accepted() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("letters", "delta\necho\nfoxtrot\n");

    ucmd.args(&["letters", "%%"]).succeeds().stdout_only("19\n");
    assert_eq!(at.read("xx00"), "delta\necho\nfoxtrot\n");
}

/// `-z` must not remove an existing file that this run never created.
#[test]
fn test_elide_empty_files_keeps_input_on_invalid_pattern() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("xx00", "original data\n");

    ucmd.args(&["-z", "-k", "xx00", "/[/"]).fails_with_code(1);

    assert_eq!(at.read("xx00"), "original data\n");
}

/// `-z` must not remove an existing split file that could not be opened for writing.
#[test]
#[cfg(unix)]
fn test_elide_empty_files_keeps_file_it_failed_to_create() {
    // Root can open a read-only file for writing, so File::create would not fail.
    if rustix::process::geteuid().is_root() {
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input", "a\nb\n");
    at.write("xx00", "KEEP THIS\n");
    at.set_mode("xx00", 0o444);

    ucmd.args(&["-z", "-k", "input", "2"])
        .fails_with_code(1)
        .stderr_is("csplit: xx00: Permission denied\n");

    assert_eq!(at.read("xx00"), "KEEP THIS\n");
}

#[test]
fn test_repeat_count_overflow() {
    // Repro for #12495: a `{N}` count above usize::MAX used to panic on
    // `parse::<usize>().unwrap()`; it must now fail cleanly.
    new_ucmd!()
        .args(&["numbers50.txt", "10", "{99999999999999999999999999999999}"])
        .fails_with_code(1)
        .stderr_is("csplit: '{99999999999999999999999999999999}': invalid pattern\n");
}

#[test]
fn test_repeat_count_saturates_at_usize_max() {
    // Repro for #12495: the `+ 1` on a usize::MAX count used to overflow.
    // usize::MAX is formatted so the count parses on 32- and 64-bit alike.
    let max = usize::MAX;
    new_ucmd!()
        .args(&["numbers50.txt", "10", &format!("{{{max}}}")])
        .fails_with_code(1)
        .stderr_is("csplit: '10': line number out of range on repetition 5\n");
}

#[test]
fn test_match_offset_overflow() {
    // Repro for #12495: a `/regex/OFF` offset outside i32 range used to panic
    // on `parse().unwrap()`; it must now fail cleanly.
    new_ucmd!()
        .args(&["numbers50.txt", "/9$/-2147483649"])
        .fails_with_code(1)
        .stderr_is("csplit: '/9$/-2147483649': line number out of range\n");
}

#[test]
fn test_line_number_after_match_at_last_line_out_of_range() {
    // Repro for #17428: a numeric operand that refers to a line the preceding
    // regex split already covered must fail like GNU when the match is the
    // last line of the input, and no split files may remain on disk.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^end$/", "2"])
        .pipe_in("one\ntwo\nend\n")
        .fails_with_code(1)
        .stderr_is("csplit: '2': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("the test directory should be usable")
        .count();
    assert_eq!(count, 0, "no split files must remain after the error");
}

#[test]
fn test_line_number_equal_to_matched_line_out_of_range() {
    // Repro for #17428: even an operand equal to the matched line's number
    // fails when no input follows the match; GNU reports the same error.
    new_ucmd!()
        .args(&["-", "/^end$/", "3"])
        .pipe_in("one\ntwo\nend\n")
        .fails_with_code(1)
        .stderr_is("csplit: '3': line number out of range\n");
}

#[test]
fn test_line_number_after_match_with_input_left() {
    // The operand refers to an already-consumed line, but input follows the
    // match: GNU accepts it and yields an empty split in the middle.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^end$/", "2"])
        .pipe_in("one\ntwo\nend\nlast\n")
        .succeeds()
        .stdout_only("8\n0\n9\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "one\ntwo\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "end\nlast\n");
}

#[test]
fn test_equal_numeric_operands_with_last_line_pending() {
    // A numeric operand equal to the pending line stays valid when the
    // previous pattern was numeric too: the split in the middle is empty and
    // the remainder goes to the final file.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "2", "2"])
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_is("2\n0\n2\n")
        // GNU prints the same-parse-value warning and still exits 0.
        .stderr_is("csplit: warning: line number '2' is the same as preceding line number\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "a\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "b\n");
}

#[test]
fn test_first_operand_one_on_single_line() {
    // An operand equal to the first line is valid even at EOF: GNU yields an
    // empty first split and the remainder in the second file.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "1"])
        .pipe_in("a\n")
        .succeeds()
        .stdout_only("0\n2\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 2);
    assert_eq!(at.read("xx00"), "");
    assert_eq!(at.read("xx01"), "a\n");
}

#[test]
fn test_regex_after_number_matches_line_read_ahead() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "2", "/^two$/"])
        .pipe_in("one\ntwo\nthree\nfour\nfive\nsix\n")
        .succeeds()
        .stdout_only("4\n0\n24\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "one\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "two\nthree\nfour\nfive\nsix\n");
}

#[test]
fn test_regex_after_number_matches_peeked_line() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^b$/+1", "2", "/^d$/"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_only("4\n0\n2\n4\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), "a\nb\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "c\n");
    assert_eq!(at.read("xx03"), "d\ne\n");
}

#[test]
fn test_number_after_match_with_positive_offset() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^b$/+1", "2"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_only("4\n0\n6\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "a\nb\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "c\nd\ne\n");
}

#[test]
fn test_number_after_match_with_positive_offset_out_of_range() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^b$/+1", "2"])
        .pipe_in("a\nb\nc\n")
        .fails_with_code(1)
        .stdout_is("4\n0\n")
        .stderr_is("csplit: '2': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("the test directory should be usable")
        .count();
    assert_eq!(count, 0, "no split files must remain after the error");
}

#[test]
fn test_number_after_match_with_negative_offset() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^d$/-1", "2"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_only("4\n0\n6\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 3);
    assert_eq!(at.read("xx00"), "a\nb\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "c\nd\ne\n");
}

#[test]
fn test_number_after_match_with_negative_offset_out_of_range() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^d$/-1", "2"])
        .pipe_in("a\nb\nc\nd\n")
        .fails_with_code(1)
        .stdout_is("4\n0\n")
        .stderr_is("csplit: '2': line number out of range\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("the test directory should be usable")
        .count();
    assert_eq!(count, 0, "no split files must remain after the error");
}

#[test]
fn test_number_between_offset_patterns() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^b$/+1", "2", "/^e$/-1"])
        .pipe_in("a\nb\nc\nd\ne\nf\n")
        .succeeds()
        .stdout_only("4\n0\n2\n6\n");

    let count = glob(&at.plus_as_string("xx*"))
        .expect("there should be splits created")
        .count();
    assert_eq!(count, 4);
    assert_eq!(at.read("xx00"), "a\nb\n");
    assert_eq!(at.read("xx01"), "");
    assert_eq!(at.read("xx02"), "c\n");
    assert_eq!(at.read("xx03"), "d\ne\nf\n");
}

#[test]
fn test_negative_offset_context_not_matched_after_number() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "2", "/^d$/-1", "/^c$/"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .fails_with_code(1)
        .stdout_is("2\n2\n6\n")
        .stderr_is("csplit: '/^c$/': match not found\n");
}

#[test]
fn test_number_then_regex_does_not_match_offset_break_line() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-", "/^b$/+1", "2", "/^c$/"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .fails_with_code(1)
        .stdout_is("4\n0\n6\n")
        .stderr_is("csplit: '/^c$/': match not found\n");
}
