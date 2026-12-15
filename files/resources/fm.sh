# `fm`: lsf, able to change the shell's directory (its `cd` verb and alt-enter). For bash and zsh:
#     source /usr/share/lsf/fm.sh
function fm {
    local cmd cmd_file code
    cmd_file=$(mktemp) || return
    if command lsf --outcmd "$cmd_file" "$@"; then
        cmd=$(<"$cmd_file")
        command rm -f -- "$cmd_file"
        eval "$cmd"
    else
        code=$?
        command rm -f -- "$cmd_file"
        return "$code"
    fi
}
