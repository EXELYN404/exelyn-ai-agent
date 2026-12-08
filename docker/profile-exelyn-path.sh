# shellcheck shell=sh
# Installed as /etc/profile.d/exelyn.sh. Debian's /etc/profile resets PATH for
# every login shell (`bash -l`, `docker exec <c> bash -l`, ssh, the terminal
# tool's background `bash -lic`), dropping the image's ENV PATH dirs, so bare
# `exelyn` exits 127 there. Put them back in the ENV PATH order; dirs a login
# PATH already lists keep their position.
for __exelyn_p in /opt/data/.local/bin /opt/exelyn/.venv/bin /opt/exelyn/bin; do
    case ":$PATH:" in
        *":$__exelyn_p:"*) ;;
        *) PATH="$__exelyn_p:$PATH" ;;
    esac
done
unset __exelyn_p
export PATH
