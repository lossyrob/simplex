# CommonBasis

**What work remains, and how would we know we were done?**

CommonBasis explores how people and agents can use evidence to compare designs, revise plans and check whether earlier work still serves its purpose. The [goal for teams using different tools](docs/design/overview.md#how-factories-could-participate) is to share what they intend to build, what the evidence supports and what work remains. Each team could keep its own workflow.

Today, [this project’s local checkpoint](NEXT.md) shows what an agent checked and what it proposes next. A person decides what to authorize.

With the [Rust CLI](docs/cli.md), agents can leave findings and a maintainer can publish a reviewed claim with its evidence in SQLite or PostgreSQL. A later linked challenge appears beside the claim without rewriting the earlier view.

Working on a file? [Read the notes people connected to it](docs/cli.md#find-contributions-while-you-work) with `commonbasis context --source PATH`. Add [`--explain`](docs/cli.md#recover-a-decision-made-on-a-reply) to see which claims a reviewer evaluated against a report or a reply. If a finding also matters elsewhere, explain why with `commonbasis relate`. Another reader can question that connection separately.

**Coming from Simplex?** Use `commonbasis` for new work. The `simplex` command still works. [Upgrade an existing installation](docs/cli.md#install-and-switch-local-builds) to add the new command. Keep your profiles, project and receipts. [Follow the rename](https://github.com/lossyrob/commonbasis/issues/140).

**[Why try a shared store when we have Markdown and issues?](docs/intent/coordination.md)** Read what broke down across workstreams, what a simpler approach could still solve and how to tell if shared knowledge steers an agent wrong.

## Start with a failure

Suppose we want every server in a preview to serve the approved catalog. A and B pass, and an inventory says those are all the servers. Then someone discovers a second enrollment path.

Our checker keeps reporting success until someone explicitly adds the new observation to the question. **The information was recorded, but it never reached the decision.** The original results for A and B still matter. What needs another look is the claim that they cover the fleet.

The [first open question](experiments/catalog/03-bootstrap.md) is whether a fresh agent can find the affected conclusion, investigate it and leave the operator only the judgment that requires human authority.

## Working principles

- **Keep intent, evidence and decisions distinct.** A design describes what we want. A test tells us what happened under particular conditions. Accepting a risk changes what we are willing to do.
- **Start small.** Let ordinary work build the knowledge base. Add detail where a distinction changes a decision.
- **Make uncertainty useful.** Show what remains unresolved, which outcomes depend on it and what observation could settle it.
- **Protect attention.** A working agent can leave a one-sentence friction report. Later analysis can look for patterns across reports.
- **Keep people accountable.** Operators set direction, delegate authority and decide which risks to accept. Record when a decision should be revisited.

## Run the first experiment

The [catalog experiment](experiments/catalog/) uses synthetic observations and a small Boolean model. It checks design assumptions, evaluates evidence within a declared scope and explores combinations of checks that could resolve an open question. Selecting the relevant evidence is still manual. Continuous scheduling and automatic discovery remain open design problems.

With Python 3.9 or later, from the repository root, run

```sh
cd experiments/catalog
python3 -B check.py
python3 -B test_propagation.py
python3 -B -m unittest -v
```

On Windows, replace `python3` in all three commands with `py -3` or `python`, whichever starts Python 3.9 or later on your machine.

The example runs offline with the Python standard library. Compare the [worked results](experiments/catalog/results.md) with [what changes when investigations finish in different orders](experiments/catalog/02-propagation.md).
