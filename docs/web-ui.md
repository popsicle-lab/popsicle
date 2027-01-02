# Web UI tour

**English** · [简体中文](web-ui.zh-CN.md)

Run `popsicle ui` in your project. It starts a local server and opens the browser. The pages show the same
data as the CLI, and the command for each page is listed below.

Press ⌘K (Ctrl K on Windows and Linux) to jump to any page or to search issues, rules, promises, tasks, and decision
records. The button in the bottom left corner switches between light and dark; by default the pages follow the system.

The screenshots come from a sample shop with two products, `orders` and `reports`. The orders are made up;
the verdicts come from real runs of popsicle with intent-lang 0.6.0.

- [Home](#home): what needs you, and what is in progress
- [Issues](#issues): how far everything is, and who waits for whom
- [Products](#products): what each product can do, promises and evidence, decision records, states, traces, requirement changes
- [Topics](#topics): what to do next, and who waits for whom
- [Decisions](#decisions): questions only a person can answer
- [Machines](#machines): which machine is busy, what is running, and what the log says
- [Other pages](#other-pages)

## Home

![Home page: one question waits for a decision and five issues are under way; beside them the build machines, the main line, and the last acceptance, which passed before but not on what is there now](images/en/home.png)

**Needs you** collects approvals, failed checks, required rebases, expired claims, and open questions.
Below it are the runs under way, each with its stage, the last note, and who works on it. **What to do
next** gives the first few things that can be started, with a button to copy the command.

On the right are the slots in use on the build machines, the machines that need a look, the main line, and the last
acceptance. The main line has to be asked from GitHub, which happens when you click **Ask**.

When the workspace is shared by a team, the bottom left corner shows how fast the team host answers, or that it
cannot be reached.

CLI: `popsicle context`

## Issues

![Board: two issues are ready, one of them held up by a directory in use; one waits for PROJ-2, and four are under way](images/en/board.png)

The board puts every issue in one column: ready, waiting for others, under way, awaiting joint acceptance, needs a
person, or done. The engine decides which one, so cards cannot be dragged.

The **List** groups by status, topic, product, or pipeline, and can be sorted and filtered. What you pick is kept in the
address, so you can send it to someone. Keys: `j` and `k` to move, `Esc` to close, `c` to create.

CLI: `popsicle issue list`

## Products

Each product is a card: what it is for, and its capabilities with what is verified of them. Open one to see a card per capability,
in the order the requirements declare them, with its promises. What is declared and not promised yet, promises without a
capability, and rules no promise refers to are listed as well. Switch to **Outline** to read rule by rule, or to **Table** to sort.

The search box looks through the rules, promises, tasks, and decision records of every product, and says how
many matches it does not show. Pick a product to see its six tabs. **Tasks** lists what users want to get done, and
says in what state the documents are: good, needs work, or serious, and what is missing. It says nothing about acceptance.

![A card for each capability of the orders: paying and cancelling holds, shipping is unproven, and nothing is promised about refunds yet](images/en/capabilities.png)

### Promises

![Promises tab: the outline on the left, the clauses of the Ship rule in the middle, its source and evidence on the right](images/en/product-map.png)

Pick a capability, a promise or a rule, and the outline stays on the left. It keeps the declared order; the top of the page
counts the rules that are violated or unproven, and a click shows only those. A rule has its clauses and examples; next to them
are the decision it comes from, what its acceptance binding calls in the implementation, and the run that tested it. A rule
without a binding says so. When a bounded search uses it, a link leads to **Traces**.

| Verdict | Meaning |
|---|---|
| holds | An acceptance run tested what you have checked out, and it passed |
| held before | It passed, but the evidence is not about what you have checked out |
| violated | An acceptance run tested it, and it failed |
| unproven | At least one rule or clause has no result yet, or was left to a person |
| no evidence | No acceptance run has anything on it |

Evidence counts only on the terms a check result is reused on: the same commit, no uncommitted changes, the same check
configuration, the same tools, and a report that is still there. When something differs, the top of the page says what, and
so does the evidence next to a rule.

CLI: `popsicle product map orders`

### Decisions behind the rules

![A decision record: look at the order again before it ships, with context, decision, and what is left out; its contents on the right](images/en/record.png)

Why a rule is the way it is. Open a record from the source of a rule, or browse the **Decisions** tab of the product. If
several records have the same number, all of them are shown.

### States

![States tab: an order goes from Placed to Paid to Shipped, or to Cancelled before it ships](images/en/states.png)

The state machines declared in the requirements. Select a transition to see its conditions and whether they
were tested. Needs intent-lang 0.6.0 or later.

### Traces

![Traces tab: with one rule left out on purpose, three steps ship a cancelled order; the implementation refuses the third step](images/en/traces.png)

Some defects appear only when steps happen in a certain order. In the sample, a customer pays and cancels,
and then the warehouse receives the old shipping request.

- One card leaves out the rule `Ship/still_wanted` on purpose, to check that the search would notice.
  Three steps are enough to ship a cancelled order.
- The other card has every rule. No bad order of events was found within the listed limits.
- The last line of the card without the rule replays those steps on the real code. It refuses the third step. When several checks replay the same steps, each has a line of its own.

These results are kept apart from acceptance, are never shown in green, and never make a rule "hold". To fill this tab, bind
`intent explore` and `intent replay` as checks. Needs intent-lang 0.6.0 or later.

CLI: `popsicle product traces orders`

### Changes

![Changes tab: a stricter rule for cancelling may refuse existing callers, for example 31 minutes after paying](images/en/spec-changes.png)

What a change to the requirements means for the people who rely on them. Here, someone wants to stop
cancellations 30 minutes after payment. The page says that existing calls may now be refused and gives an
example: a paid order after 31 minutes.

By default, it compares your working tree with the commit where the branch left the main line. Enter another
commit to compare with that one.

CLI: `popsicle product changes orders`, as Markdown you can paste into a pull request

## Topics

![Topics page: two runs, a topic and an issue can go on, five issues wait, each with the reason; the open topic has to be verified again because two commits came after its acceptance](images/en/topics.png)

**Next** lists what can be done now, with the command to run. Everything else says what it waits for: another
issue, a session that has claimed the stage, a directory in use, an open question, or a run whose directory is on
another machine. A topic whose issues are all closed is not finished: it goes on here until it is verified, pushed, merged and
closed. A step that leaves your machine, such as a push, is marked: agree to it first.

A **topic** below it groups issues that are delivered together. They share one worktree and a branch, and the
acceptance runs once for all of them.

**New topic** makes one from issues that have not started. Open a topic to add another issue: this works until the
topic is closed, also while its issues are in progress or after they passed. The topic then waits for the new issue and
is verified again. An issue belongs to at most one open topic; its page on **Issues** links to the topic.

Topics and the order of issues are stored in the state database. For a team that is the database of the team host, so
every machine sees the same topics.

Open a topic to see where its delivery is and what comes next. What GitHub says is as old as the time shown next to it;
**Is it finished?** asks again. If your project does not use pull requests, set `workflow.delivery` to `push` or `local`.

CLI: `popsicle next`, `popsicle topic list`, `popsicle topic add <topic> --issue <KEY>`

## Decisions

![Decisions page: an open question with two options that holds up PROJ-6, and a decided one with who decided and why](images/en/decisions.png)

An agent records a question instead of guessing. Until someone answers, the issues it holds up cannot start or
complete a stage. The answer keeps who decided and why. If the session that asked also answered, the page says so.

CLI: `popsicle decision list`

## Machines

![Machines page: build-mac uses two of its three slots; the panel shows its resources, what it runs, and what can be done with it](images/en/machines.png)

Each machine is one row. Machines that take no work or are short of resources come first, with the reason. Open
one to see its resources and what it runs, or to pause it, change its slots, rename it, or retire it. Register a machine
once with `popsicle machine register`.

![Queue: one load test uses two of three slots; the second one is queued because it needs two and one is free](images/en/queue.png)

Checks with `background: true` run in a queue on this machine and continue when you close the terminal. A
waiting check says why it waits. Open one to read the log of each attempt: the end comes first, and you can ask for more.
If the list is cut, it says how many jobs are left out.

### Machines over SSH

![Queue with a machine over SSH: above the list, how many jobs build runs and queues, with details and without; below, the jobs of projects this computer has](images/en/machines-ssh.png)

Run `popsicle machine add --ssh <alias>` once, with an alias of your SSH configuration. That machine and its queue are then
listed beside this one, marked SSH. Both ends need a Popsicle newer than 0.15.0, and the other machine must be registered there.

You can look, not act: pause, cancel, or read logs on that machine. If it does not answer, the page says why and when it was last
seen, and keeps what it saw then. Above the list, each machine has its number
of running and queued jobs, those of projects this computer does not have as well: they are only counted. No jobs does not mean idle: GitHub runners and other load are not seen.

CLI: `popsicle machine list`, `popsicle queue list`, `popsicle queue log <job>`

## Other pages

| Page | What it answers | CLI |
|---|---|---|
| Runs | Which stage is a run in, what was checked, and with what result? | `popsicle pipeline status --run <id>` |
| Mainline | Is the default branch healthy? If not, which merge broke it? Which pull request can go next? Needs `gh`. | `popsicle mainline` |
| Packs | Which version of the workflows do new runs use, and who still uses the others? | `popsicle pack list` |
| Metrics | How much time do checks take, what ran for nothing, and how often does work pass the first time? | `popsicle metrics` |
| Settings | Language, approval mode, and other project preferences; what popsicle stores on this machine and what can be removed | `.popsicle/project.yaml`, `popsicle cache` |

The [command reference](../intent-coder/guides/commands.md) has the details.
