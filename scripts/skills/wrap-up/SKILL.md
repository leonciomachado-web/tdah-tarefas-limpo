---
name: wrap-up
description: "Use when the user is about to end a Claude Code session (\"/wrap-up\", \"I'm leaving\", \"let's close this session\", \"done for today\"). Records where the work stopped in _HANDOFF.md, saves lasting decisions to memory, and completes, creates or adjusts tasks in the Tarefas app."
---

# Wrap up the session

Goal: close the session so that the next one can start in 30 seconds. Nothing important should
live only in this conversation.

Ground rules:

- Record only what this session shows. Mark anything you did not confirm as "not verified".
- Delete nothing. Make small edits; do not rewrite whole files.
- No guilt. An unfinished task is information, not a failure.

## Setting: ask before writing tasks

`ASK_BEFORE_WRITING_TASKS = yes`

- `yes`: show the task changes in one list, wait for one ok, then write them all.
- `no`: write them directly and report the ids at the end, so the user can undo any of them.

The handoff and the memory are always written directly and reported at the end.

## 1. Handoff: where we stopped

1. Find the closest `_HANDOFF.md`, in the current folder or in a parent folder. If there is none,
   ask where to create it.
2. If the file has more than 100 lines or about 12 KB, make room first: move what is no longer
   current, word for word, to `_history/HANDOFF-until-YYYY-MM-DD.md`.
3. Update the "where we stopped" block with today's date: what was done, what the user decided,
   what is still open, and **the next concrete step**.
4. Keep the block under about 800 characters, one idea per line. Put details in a work file and
   leave only its path here.

Test: could someone who opens this file tomorrow know in 30 seconds where things are and what to do?

## 2. Memory: what outlives this session

Skip this step if the project has no Claude Code memory folder.

1. Read `MEMORY.md` first. It is the index.
2. One subject, one note. If a note about the subject exists, edit it. Create a new one only for a
   new subject. Fix what is out of date.
3. Save only what lasts and is not already in the code or in git: decisions and their reasons,
   constraints, preferences, techniques.
4. **Status is not memory.** What was sent, what is waiting and what comes next belong in the handoff.
5. Do not carry content from one client or project into another one's memory.

## 3. Tasks: what goes to the app

This step uses the `tarefas` MCP server. If its tools are not available, say so, list the changes
in the chat and go on.

1. Call `list_tasks` for this session's workspace. If the answer says `truncado: true`, ask for the
   next page: send its `proximoCursor` back as `cursor`. If the folder does not map to a known workspace, ask which one to use.
2. Sort what happened into three groups:
   - **Done here** (`complete_task`): only tasks that this conversation proves are finished.
   - **New** (`create_task`): things that came up and have no task yet. Look for duplicates first.
   - **Changed** (`update_task`): only dates and details that the user decided.
3. **Every new task gets a `deadline`.** If the user gave no date, pick a realistic one, look at what
   is already planned so that you do not pile tasks up, and say that you picked it.
   - `plannedFor` is never later than `deadline`.
   - A subtask is never due after its parent.
   - Fill in `sourcePath` with the full path when the task belongs to a real folder.
4. Never write down as fact a deadline that comes from outside (a client, a website, a court) if you
   did not check it. Create a task to check it instead.
5. Do not edit tasks that this session did not touch. If one of them has no deadline, use
   `propose_deadline`: it only creates a suggestion that the user accepts or discards in the app, so
   it needs no ok here. Call `list_suggestions` with `status: "rejected"` first and do not repeat a
   date that the user already turned down.
6. Follow the setting above: one ok for the whole list, or write directly.

## 4. Report

In a few lines, say:

- **Handoff:** which file and which block changed.
- **Memory:** which notes changed.
- **Tasks:** ids completed, created and changed, and which dates you picked.
- **Not saved:** what, and why.

End with: "Saved. You can close the session." Say it only if everything was saved.
