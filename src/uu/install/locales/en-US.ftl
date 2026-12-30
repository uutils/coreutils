install-about = Copy SOURCE to DEST or multiple SOURCE(s) to the existing
  DIRECTORY, while setting permission modes and owner/group
install-usage = install [OPTION]... [FILE]...

# Help messages
install-help-ignored = ignored
install-help-compare = compare each pair of source and destination files, and in some cases, do not modify the destination at all
install-help-directory = treat all arguments as directory names. create all components of the specified directories
install-help-create-leading = create all leading components of DEST except the last, then copy SOURCE to DEST
install-help-group = set group ownership, instead of process's current group
install-help-mode = set permission mode (as in chmod), instead of rwxr-xr-x
install-help-owner = set ownership (super-user only)
install-help-preserve-timestamps = apply access/modification times of SOURCE files to corresponding destination files
install-help-strip = strip symbol tables
install-help-strip-program = program used to strip binaries
install-help-target-directory = copy all SOURCE arguments into DIRECTORY
install-help-no-target-directory = treat DEST as a normal file
install-help-verbose = explain what is being done
install-help-preserve-context = preserve security context
install-help-context = set security context of files and directories
install-help-default-context = set SELinux security context of destination file and each created directory to default type
install-help-unprivileged = do not require elevated privileges to change the owner, the group, or the file flags of the destination

# Error messages
install-error-dir-needs-arg = { $util_name } with -d requires at least one argument.
install-error-create-dir-failed = cannot create directory { $path }
install-error-chmod-failed = failed to chmod { $path }
install-error-chmod-failed-detailed = { $path }: chmod failed with error { $error }
install-error-chown-failed = failed to chown { $path }: { $error }
install-error-target-not-dir = target { $path }: { $error }
install-error-target-stat = cannot stat { $path }: { $error }
install-error-create-regular-file = cannot create regular file { $path }: { $error }
install-error-cannot-open-for-reading = cannot open { $path } for reading: { $error }
install-error-backup-failed = cannot backup { $from }: { $error }
install-error-read-failed = error reading { $path }: { $error }
install-error-copy-failed = error copying { $from } to { $to }: { $error }
install-error-restore-backup = cannot restore { $dest } from { $backup }: { $error }
install-error-strip-failed = strip program failed: { $error }
install-error-strip-abnormal = strip process terminated abnormally - exit code: { $code }
install-error-strip-terminated = strip process terminated abnormally
install-error-metadata-failed = metadata error
install-error-invalid-user = invalid user: { $user }
install-error-invalid-group = invalid group: { $group }
install-error-omitting-directory = omitting directory { $path }
install-error-not-a-directory = failed to access { $path }: Not a directory
install-error-target-dir-access = failed to access { $path }: { $error }
install-error-existing-file-not-directory = cannot create directory { $path }: File exists
install-error-override-directory-failed = cannot overwrite directory { $dir } with non-directory { $file }
install-error-same-file = { $file1 } and { $file2 } are the same file
install-error-extra-operand = extra operand { $operand }
{ $usage }
install-error-not-permitted = cannot remove { $path }: Operation not permitted
install-error-invalid-mode = Invalid mode string: { $error }
install-error-mutually-exclusive-target = Options --target-directory and --no-target-directory are mutually exclusive
install-error-mutually-exclusive-compare-strip = Options --compare and --strip are mutually exclusive
install-error-missing-file-operand = missing file operand
install-error-missing-destination-operand = missing destination file operand after { $path }
install-error-failed-to-remove = Failed to remove existing file { $path }. { $error }
install-error-will-not-overwrite-just-created = will not overwrite just-created { $dest } with { $source }
install-error-multiple-target-directories = multiple target directories specified

# Warning messages
install-warning-context-ignored = ignoring --context; it requires an SELinux-enabled kernel
install-warning-compare-ignored = the --compare (-C) option is ignored when you specify a mode with non-permission bits
install-warning-no-strip-with-program = WARNING: ignoring --strip-program option as -s option was not specified

# Verbose output
install-verbose-creating-directory-step = install: creating directory { $path }
install-verbose-removed = removed { $path }
install-verbose-backup = (backup: { $backup })
install-error-backing-up-destroy-source = backing up { $dest } might destroy source;  { $source } not copied
