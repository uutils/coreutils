chmod-about = Change the mode of each FILE to MODE.
  With --reference, change the mode of each FILE to that of RFILE.
chmod-usage = chmod [OPTION]... MODE[,MODE]... FILE...
  chmod [OPTION]... OCTAL-MODE FILE...
  chmod [OPTION]... --reference=RFILE FILE...
chmod-after-help =
  MODE can be symbolic (such as u+x or g-w) or numeric (such as 755).

  In a symbolic mode, u selects the owner, g the group, o other users,
  and a all three. Use + to add permissions, - to remove them, or = to
  set permissions for the selected users. If no users are selected,
  the current umask limits which bits the operation affects.

  The letters r, w, and x denote read, write, and execute (or directory
  search) permissions. X applies execute/search permission only to directories
  or files that already have an execute bit set. The letters s and t
  select the set-user-ID/set-group-ID bits and the sticky bit, respectively.
  A single u, g, or o after an operator copies that class's read, write,
  and execute permissions. Separate multiple mode clauses with commas.

  A numeric mode is an octal value from 0 to 7777. The last three digits
  describe owner, group, and other permissions: add 4 for read, 2 for
  write, and 1 for execute/search. The optional leading digit selects
  special bits: 4 for set-user-ID, 2 for set-group-ID, and 1 for sticky.
  A numeric mode with + or - adds or removes the specified bits.
  On directories, a plain numeric mode of fewer than five digits
  preserves existing set-user-ID and set-group-ID bits. To replace those
  bits, use an explicit = prefix or pad the mode to five digits with
  leading zeros (for example, 00755 instead of 0755).

  Examples:
    chmod u+x script.sh       Add execute permission for the owner.
    chmod g-w,o-r file        Remove group write and other read permissions.
    chmod 640 file            Set owner read/write, group read, and no other permissions.
chmod-error-dangling-symlink = cannot operate on dangling symlink {$file}
chmod-error-cannot-dereference = cannot dereference {$file}: {$error}
chmod-error-no-such-file = cannot access {$file}: No such file or directory
chmod-error-preserve-root = it is dangerous to operate recursively on {$file}
  chmod: use --no-preserve-root to override this failsafe
chmod-error-preserve-root-same-as = it is dangerous to operate recursively on {$file} (same as '/')
  chmod: use --no-preserve-root to override this failsafe
chmod-error-permission-denied = cannot access {$file}: Permission denied
chmod-error-invalid-mode-operand = invalid mode: {$operand}
chmod-error-cannot-read-directory = cannot read directory {$file}: {$err}
chmod-error-new-permissions = {$file}: new permissions are {$actual}, not {$expected}
chmod-error-changing-permissions = changing permissions of {$file}: {$err}
chmod-error-missing-operand = missing operand
chmod-error-reference-stat = failed to get attributes of { $file }: { $error }

# Help messages
chmod-help-print-help = Print help information.
chmod-help-changes = like verbose but report only when a change is made
chmod-help-quiet = suppress most error messages
chmod-help-verbose = output a diagnostic for every file processed
chmod-help-no-preserve-root = do not treat '/' specially (the default)
chmod-help-preserve-root = fail to operate recursively on '/'
chmod-help-recursive = change files and directories recursively
chmod-help-reference = use RFILE's mode instead of MODE values

# Verbose messages
chmod-verbose-neither-changed = neither symbolic link {$file} nor referent has been changed
chmod-verbose-mode-retained = mode of {$file} retained as {$mode_octal} ({$mode_display})
chmod-verbose-failed-change = failed to change mode of {$file} from {$old_mode} ({$old_mode_display}) to {$new_mode} ({$new_mode_display})
chmod-verbose-mode-changed = mode of {$file} changed from {$old_mode} ({$old_mode_display}) to {$new_mode} ({$new_mode_display})
chmod-verbose-could-not-be-accessed = {$file} could not be accessed
