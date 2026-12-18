#!/bin/bash
# A pre-push hook that waits, so that a push is still running when it is canceled.  usage: slowhook.sh <clone> on|off
h="$1/.git/hooks/pre-push"
if [ "$2" = on ]; then printf '#!/bin/sh\nsleep 25\n' > "$h"; chmod +x "$h"; else [ -e "$h" ] && mv "$h" "$h.old-$(date +%s)"; fi
exit 0
