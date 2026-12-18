#!/bin/bash
# Throwaway git repository for the version control chapters, made from the To Do sample.  usage: mkrepo.sh <project folder> <variant>
#   basic     one commit, a branch `topic` that rewords the About text, an untracked NOTES.txt        (chapter 54)
#   conflict  main and topic reword the same three lines, a branch `docs`, a bare remote `origin`     (chapter 56)
#   history   five commits by three people on main                    (chapter 57)
#   remote    two commits and a bare remote `origin` with the same history                           (chapters 55, 58)
set -e
cd "$1"
variant=${2:-basic}
commit() { # commit <author> <date> <message>
  GIT_AUTHOR_NAME="$1" GIT_AUTHOR_EMAIL="$(echo "$1" | tr 'A-Z ' 'a-z.')@example.com" GIT_AUTHOR_DATE="$2" GIT_COMMITTER_DATE="$2" git commit -qam "$3"
}
[ -n "$3" ] && [ -e "$3" ] && mv "$3" "$3.old-$(date +%s)"
git init -q -b main
git config user.name "Dana Reyes"
git config user.email "dana@example.com"
git config core.autocrlf false
git add -A && git commit -qm "Start the To Do sample" --date="2026-11-02T10:00:00"
reword() { sed -i "s/$1/$2/" src/main_form.rs; }
case "$variant" in
basic)
  git checkout -q -b topic
  reword 'A sample of Final Forge' 'A small sample of Final Forge'
  git commit -qam "Shorten the About text"
  git checkout -q main
  echo "Ideas for the To Do sample" > NOTES.txt ;;
conflict)
  git checkout -q -b docs
  echo "Ideas for the To Do sample" > NOTES.txt
  git add NOTES.txt && git commit -qm "Add notes"
  git checkout -q -b topic main
  reword 'A sample of Final Forge' 'A small sample of Final Forge'
  reword 'Nothing to do. Type a task' 'Nothing to do yet. Type a task'
  reword 'Could not save {}' 'Saving {} failed'
  git commit -qam "Reword the messages for a friendlier tone"
  git checkout -q main
  reword 'A sample of Final Forge' 'A To Do sample of Final Forge'
  reword 'Nothing to do. Type a task' 'No tasks. Type a task'
  reword 'Could not save {}' 'Cannot save {}'
  git commit -qam "Reword the messages to be shorter"
  git init -q --bare -b main "$3"
  git remote add origin "$3"
  git push -q -u origin main ;;
history)
  reword 'Nothing to do. Type a task' 'Nothing to do. Add a task'
  commit "Sam Okafor" "2026-11-05T09:30:00" "Say Add a task when the list is empty"
  reword '{l} of {n} left.' '{l} of {n} still open.'
  commit "Mei Tanaka" "2026-11-09T14:10:00" "Count the open tasks"
  sed -i 's/^\/\/! Event handlers/\/\/! The event handlers/' src/main_form.rs
  commit "Dana Reyes" "2026-11-12T16:45:00" "Rename the file header"
  reword 'A sample of Final Forge' 'A sample of Final Forge, built with ccl'
  commit "Mei Tanaka" "2026-11-16T11:20:00" "Mention ccl in the About text"
  reword 'All {n} done.' 'All {n} tasks done.'
  commit "Sam Okafor" "2026-11-19T08:55:00" "Say tasks when all are done"
  echo "build output" > build.log ;;
remote)
  git init -q --bare -b main "$3"
  git remote add origin "$3"
  git push -q -u origin main ;;
esac
