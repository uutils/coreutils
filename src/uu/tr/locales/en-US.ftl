tr-about = Translate or delete characters
tr-usage = tr [OPTION]... SET1 [SET2]
tr-after-help = Translate, squeeze, and/or delete characters from standard input, writing to standard output.

  In SET1 and SET2 a character stands for itself, except:
    \NNN       the byte with octal value NNN (1 to 3 digits)
    \\ \a \b \f \n \r \t \v  backslash and C escapes
    a-z        the characters from a to z
  { "  [c*N]" }      c repeated N times; N is octal if it starts with 0
  { "  [c*]" }       in SET2, c repeated until SET2 is as long as SET1
  { "  [:class:]" }  alnum alpha blank cntrl digit graph lower print punct
               space upper xdigit; when translating, SET2 may only use
               lower and upper, in the same place as in SET1
  { "  [=c=]" }      the character c; not in SET2 when translating
  A shorter SET2 is padded with its last character; -t cuts SET1 instead.

# Help messages
tr-help-complement = use the complement of SET1
tr-help-delete = delete characters in SET1, do not translate
tr-help-squeeze = replace each sequence of a repeated character that is listed in the last specified SET, with a single occurrence of that character
tr-help-truncate-set1 = first truncate SET1 to length of SET2
tr-help-unbuffered = do not buffer output

# Error messages
tr-error-missing-operand = missing operand
tr-error-missing-operand-translating = missing operand after { $set }
  Two strings must be given when translating.
tr-error-missing-operand-deleting-squeezing = missing operand after { $set }
  Two strings must be given when both deleting and squeezing repeats.
tr-error-extra-operand-deleting-without-squeezing = extra operand { $operand }
  Only one string may be given when deleting without squeezing repeats.
tr-error-extra-operand-simple = extra operand { $operand }
tr-error-read = { common-read-error }: { $error }
tr-error-write-error = write error

# Warning messages
tr-warning-unescaped-backslash = warning: an unescaped backslash at end of string is not portable
tr-warning-ambiguous-octal = warning: the ambiguous octal escape \{ $origin_octal } is being interpreted as the 2-byte sequence \0{ $actual_octal_tail }, { $outstand_char }
tr-warning-invalid-utf8-sequence = warning: invalid utf8 sequence

# Sequence parsing error messages
tr-error-missing-char-class-name = missing character class name '[::]'
tr-error-invalid-char-class = invalid character class { $class }
tr-error-missing-equivalence-class-char = missing equivalence class character '[==]'
tr-error-multiple-char-repeat-in-set2 = only one [c*] repeat construct may appear in string2
tr-error-char-repeat-in-set1 = the [c*] repeat construct may not appear in string1
tr-error-char-repeat-in-set2-when-not-translating = the [c*] construct may appear in string2 only when translating
tr-error-equivalence-class-in-set2-when-translating = [=c=] expressions may not appear in string2 when translating
tr-error-invalid-repeat-count = invalid repeat count { $count } in [c*n] construct
tr-error-empty-set2-when-not-truncating = when not truncating set1, string2 must be non-empty
tr-error-class-except-lower-upper-in-set2 = when translating, the only character classes that may appear in set2 are 'upper' and 'lower'
tr-error-class-in-set2-not-matched = misaligned [:upper:] and/or [:lower:] construct
tr-error-set1-longer-set2-ends-in-class = when translating with string1 longer than string2,
  the latter string must not end with a character class
tr-error-complement-more-than-one-unique = when translating with complemented character classes,
  string2 must map all characters in the domain to one
tr-error-backwards-range = range-endpoints of '{ $start }-{ $end }' are in reverse collating sequence order
tr-error-multiple-char-in-equivalence = { $chars }: equivalence class operand must be a single character

# Diagnostic labels: what the caret points at in a set
tr-diag-label-backwards-range = did you mean '{ $suggestion }'?
tr-diag-label-set1-longer-set2-ends-in-class = this set is longer than SET2
tr-diag-label-complement-more-than-one-unique = only one character may be complemented to
tr-diag-help-char-class = classes are alnum, alpha, blank, cntrl, digit, graph, lower, print, punct, space, upper and xdigit
tr-diag-help-equivalence = [=c=] stands for every character equivalent to c
tr-diag-help-repeat = [c*N] repeats c N times, [c*] pads SET2 to the length of SET1
tr-diag-help-backwards-range = a range goes from the lower character to the higher one, as in a-z
