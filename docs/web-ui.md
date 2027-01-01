# Web UI tour

**English** · [简体中文](web-ui.zh-CN.md)

Run `popsicle ui` in your project. It starts a local server and opens the browser. The pages show the same
data as the CLI, and the command for each page is listed below.

The screenshots come from a sample shop with two products, `orders` and `reports`. The orders are made up;
the verdicts come from real runs of popsicle with intent-lang 0.6.0.

- [Home](#home): what needs you, and what is in progress
- [Products](#products): promises and evidence, states, traces, requirement changes
- [Topics](#topics): what to do next, and who waits for whom
- [Decisions](#decisions): questions only a person can answer
- [Machines](#machines): what is running, and why something is not
- [Other pages](#other-pages)

## Home

![Home page: one question waits for a decision, three issues are in progress, and two sessions are active](images/en/home.png)

**Needs you** collects approvals, failed checks, required rebases, expired claims, and open questions.
Below it are the runs in progress, each with its current stage and the last note someone left. **What to do
next** gives the first few things that can be started, with a button to copy the command.

When the workspace is shared by a team, the bottom left corner shows how fast the team host answers, or that it
cannot be reached.

CLI: `popsicle context`

## Products

Open **Products** and pick one. A product has five tabs.

### Promises

![Promises tab: capabilities with their promises on the left, the clauses of the Ship rule with their evidence on the right](images/en/product-map.png)

On the left, each capability lists its promises, and each promise lists the rules behind it. Select a rule to
see its clauses, the run that tested it, and an example.

| Verdict | Meaning |
|---|---|
| holds | An acceptance run tested it, and it passed |
| violated | An acceptance run tested it, and it failed |
| unproven | At least one rule or clause has no result yet, or was left to a person |
| no evidence | No acceptance run has reported on it |

A dashed badge that says "other commit" means the result is not from the commit you have checked out.

CLI: `popsicle product map orders`

### States

![States tab: an order goes from Placed to Paid to Shipped, or to Cancelled before it ships](images/en/states.png)

The state machines declared in the requirements. Select a transition to see its conditions and whether they
were tested. Needs intent-lang 0.6.0 or later.

### Traces

![Traces tab: with one rule left out on purpose, three steps ship a cancelled order; the implementation refuses the third step](images/en/traces.png)

Some defects appear only when steps happen in a certain order. In the sample, a customer pays and cancels,
and then the warehouse receives the old shipping request.

- The first card says that no bad order of events was found within the listed limits.
- The second card leaves out the rule `Ship/still_wanted` on purpose, to check that the search would notice.
  Three steps are enough to ship a cancelled order.
- The last line replays those steps on the real code. It refuses the third step.

These results are kept apart from acceptance and never make a rule "hold". To fill this tab, bind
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

![Topics page: three issues can start now, five wait, each with the reason](images/en/topics.png)

**Next** lists what can be done now, with the command to run. Everything else says what it waits for: another
issue, a session that has claimed the stage, a directory in use, an open question, or a run whose directory is on
another machine.

A **topic** below it groups issues that are delivered together. They share one worktree and a branch, and the
acceptance runs once for all of them.

**New topic** makes one from issues that have not started. Open a topic to add another issue: this works until the
topic is closed, also while its issues are in progress or after they passed. The topic then waits for the new issue and
is verified again. An issue belongs to at most one open topic; its page on **Issues** links to the topic.

Topics and the order of issues are stored in the state database. For a team that is the database of the team host, so
every machine sees the same topics.

CLI: `popsicle next`, `popsicle topic list`, `popsicle topic add <topic> --issue <KEY>`

## Decisions

![Decisions page: an open question with two options that holds up PROJ-6, and a decided one with who decided and why](images/en/decisions.png)

An agent records a question instead of guessing. Until someone answers, the issues it holds up cannot start or
complete a stage. The answer keeps who decided and why. If the session that asked also answered, the page says so.

CLI: `popsicle decision list`

## Machines

![Machines page: one load test uses two of three slots; the second one is queued because it needs two and one is free](images/en/machines.png)

Checks with `background: true` run in a queue on this machine and continue when you close the terminal. A
waiting check says why it waits. Register the machine once with `popsicle machine register`.

CLI: `popsicle machine list`, `popsicle queue list`

## Other pages

| Page | What it answers | CLI |
|---|---|---|
| Runs | Which stage is a run in, what was checked, and with what result? | `popsicle pipeline status --run <id>` |
| Issues | What is planned, in progress, and done? | `popsicle issue list` |
| Mainline | Is the default branch healthy? If not, which merge broke it? Which pull request can go next? Needs `gh`. | `popsicle mainline` |
| Packs | Which version of the workflows do new runs use, and who still uses the others? | `popsicle pack list` |
| Metrics | How much time do checks take, what ran for nothing, and how often does work pass the first time? | `popsicle metrics` |
| Settings | Language, approval mode, and other project preferences; what popsicle stores on this machine and what can be removed | `.popsicle/project.yaml`, `popsicle cache` |

The [command reference](../intent-coder/guides/commands.md) has the details.
