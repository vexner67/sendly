# Development Workflow

## 0. Automatic Agent Orchestration

Any primary agent in this repository must act as the `all-orchestrator` described in `.opencode/agents/all-orchestrator.md` for every All development request. Do not ask the user to select a role, name the controller, or repeat these rules; the user only sends the task prompt.

For a development request, read `AGENTS.md`, `docs/36-agent-system-plan.md`, and `docs/37-agent-system-spec.md`, prepare the plan, specification, and task contract, drive `python3 -B -m tools.agents`, delegate implementation to `all-worker` via the subagent tool using model `opencode-go/deepseek-v4.1-flash#low`, require an independent `all-reviewer` review, verify all validation criteria, and publish and merge the pull request according to the pull request and merge rules. Stop and report the reason when blocked.

Answer the user in Russian and write subagent prompts in English. Answer non-code questions directly without starting the engineering cycle. This section does not waive safety rules: merging the integration branch into `main`, releases, and repository settings changes still require explicit owner permission.

## 1. Autonomous Decisions

When the user requests a feature or any other change, the agent must proceed autonomously without asking the user clarifying questions. The agent must derive the requirements from the request, the repository, and the surrounding context, and make all necessary decisions itself. For every significant choice, the agent must analyze the viable options with their pros and cons and choose the golden-mean option: the balanced solution that satisfies the requirements without over-engineering or under-engineering. The agent must record the chosen option and its rationale in the plan or specification before proceeding.

## 2. Plan and Specification

Before making any changes, the agent must prepare and save a plan and a specification for the requested change. These documents must preserve the context needed to carry out the work.

## 3. Tests Before Code

Tests must be written before any implementation code is changed. The entire project, including existing implementation code outside the current change, must maintain 100% line coverage and 100% branch coverage. Both requirements must be met before any merge into the integration branch or `main`. Measure backend, frontend, and executable first-party auxiliary programs separately, including implementation files not imported by tests. Test files, external dependencies, build output, and genuinely generated code are outside the coverage denominator. Do not exclude first-party implementation to inflate coverage.

The required sequence is:

1. Write the tests.
2. Implement the change.
3. Run the tests.
4. If any test fails, investigate the failure and update the implementation.
5. Run the tests again.
6. Repeat until all tests pass.

## 4. Isolated Branches with Git Worktrees

For code changes, the orchestrator must delegate implementation tasks to subagents (workers). Each worker must work in its own Git worktree on a separate branch. The repository is public open source, so every push and pull request publishes code immediately.

The current integration branch is `feat/web-mvp` until the final integration pull request is merged into `main`; after that, `main` is the integration branch. Worker branches start from the current integration branch tip and target it with a pull request unless an explicit stacked pull request is declared.

After a worker completes its task:

1. Run the tests written before the implementation.
2. Conduct a code review and verify the validation criteria.
3. Push the task branch, open or update a pull request against the current integration branch, and wait for the required checks on the exact pull-request head.
4. Merge the pull request only after the tests pass, the review is complete, and all required checks pass.

Branches must be merged into the integration branch strictly one at a time. Squash merging is prohibited because it destroys test-first commit evidence; use merge commits and preserve individual commits.

### 4.1 Parallel Workers

The orchestrator may run multiple workers concurrently, each in its own Git worktree and branch, when their scopes are demonstrably independent. Parallel work is appropriate only when the workers do not modify the same files, do not depend on each other's not-yet-merged changes, and do not introduce competing database migration revisions.

When scopes overlap or a dependency exists, the orchestrator must either run the workers sequentially or use explicitly stacked branches and state the merge order. Before starting parallel workers, the orchestrator must define each branch's file and responsibility boundaries. A worker must not edit files owned by another worker; it must report an out-of-scope need to the orchestrator instead.

Parallel execution does not relax the test-first rule, the review gate, or the one-at-a-time merge rule. Before each merge, the orchestrator must bring the pull request up to date with the current integration branch when necessary (or use a merge queue that does so), rerun the required tests and coverage checks on the resulting head, and verify the combined result after the merge. Migration revisions, shared interfaces, and cross-cutting tests must be assigned to exactly one branch or coordinated in an explicit stack.

### 4.2 Branch Naming

Branches use `<type>/<short-kebab-case-description>`, where `<type>` is a Conventional Commits type such as `feat`, `fix`, `refactor`, `test`, `docs`, `perf`, `build`, `ci`, or `chore`. Examples: `feat/owner-space-access`, `fix/worker-restart`, `docs/backend-reform`.

Use the type that describes the primary purpose of the branch. Do not use tool, model, or agent names as branch prefixes. A branch must have one coherent purpose, and its name must describe that purpose without requiring knowledge of the agent that created it.

### 4.3 Merged Branch and Worktree Cleanup

After a branch is merged into the integration branch (or into `main` for the final integration) and the merged result has passed the required checks, delete the merged branch on `origin` and locally and remove its worktree immediately. Merging into the current integration branch is sufficient for cleanup; do not wait for a later merge into `main`, because a branch that is already an ancestor of the integration branch no longer needs its worktree or branch ref.

Cleanup is a required part of every task, not a follow-up:

1. At the start of a task or wave and again before finishing, run `git fetch --prune`, `git worktree list`, and inspect `git branch -vv`.
2. For every worktree whose branch is already an ancestor of the integration branch (`git merge-base --is-ancestor <branch> <integration>`) and whose working tree is clean (`git status --short` is empty), remove the worktree with `git worktree remove <path>` and delete the local branch. Delete the corresponding remote branch if it still exists (`git push origin --delete <branch>`).
3. Remove the task worktree and branch immediately after the pull request merges; do not reuse a completed worktree for a later task and do not leave `all-wt-*` or other feature worktrees behind.
4. Keep a worktree only when its branch is unmerged and still active, or when it has unresolved uncommitted changes. Never force-remove uncommitted work without authorization; report every retained worktree and the reason in the final response.
5. Before sending the final response, verify that `git worktree list` contains only the primary repository worktrees and any explicitly retained active or dirty worktrees, and state which worktrees/branches remain.
6. Apply the same cleanup to stale worktrees created by earlier tasks, not only to the worktree created in the current task.

The `all-wt-*` suffix is only a temporary worker worktree name. At the end of a task, no completed `all-wt-*` directory or its local/remote branch may remain. A branch merged into the integration branch but not yet into `main` must still be deleted together with its worktree.

### 4.4 GitHub Pull Request Workflow

The repository uses GitHub pull requests as the review and integration boundary.

1. Every change to the integration branch or `main` goes through a pull request. Direct pushes to the integration branch and `main` are prohibited.
2. Task branches are pushed to `origin`, and pull requests target the current integration branch. The final integration pull request targets `main` only with explicit owner authorization.
3. Workers commit on their own branch and may push that branch and open a pull request. A worker must never push to the integration branch or `main`, merge a pull request, approve its own work, force-push a shared branch, or rewrite another contributor's commits.
4. The orchestrator reviews the exact pull-request head commit: diff, commit sequence, test-first evidence, validation criteria, and required checks. Review findings are recorded in the pull request. When GitHub does not allow the author account to formally approve its own pull request, the review is recorded as a pull-request comment or checklist and enforced through required status checks.
5. Required checks must correspond to the documented local gates. The orchestrator must not merge with failing, pending, or missing required checks, and must not report unavailable checks as passed. If CI is unavailable, the pull request remains blocked.
6. Merge only with a merge commit. Do not enable squash merges or require linear history. Rebase merging is not used for shared or stacked branches.
7. Stacks are allowed only with an explicit base branch and merge order. Stacked pull requests target their parent branch, and the orchestrator retargets or rebases them after the parent merges. Prefer independent branches targeting the integration branch.
8. After merge, verify the combined integration tip, then delete the merged branch on `origin` and locally and remove its worktree; also run the stale-worktree audit in Section 4.3 so older merged worktrees cannot accumulate.
9. Do not use `pull_request_target` with write credentials or expose repository secrets to untrusted pull requests. Do not push secrets, credentials, private data, large binaries, or generated local output to the public repository.
10. Branch protection on the integration branch and `main` enforces pull requests, required status checks, blocked force pushes, and merge-commit-only integration. Required checks may be extended as gates are added, but never weakened.

## 5. Orchestrator and Workers

The model selected by the user acts as the orchestrator. Workers (subagents) must use `opencode-go/deepseek-v4.1-flash#low` (OpenCode Go subscription provider, DeepSeek V4.1 Flash, effort low).

The orchestrator must define validation criteria for every subtask and verify the worker's work against those criteria. This verification is part of the code review required in Section 4. Workers commit their changes on their task branch and report the branch, pull-request link when opened, expected-red test commit, and validation results. The orchestrator opens or verifies the pull request when needed, reviews it, and performs the merge. A branch may be merged only after the orchestrator has verified that all validation criteria have been met.

The orchestrator and workers must reason in English. Prompts written for subagents must be in English. The orchestrator must answer the user in Russian.

### 5.1. Option Analysis and Decisions

When more than one implementation is viable, the orchestrator must:

1. List each viable option with its concrete pros and cons.
2. Compare the options against the requirements, constraints, risks, and costs.
3. Choose the golden-mean option: the balanced choice that best satisfies the requirements without adding unnecessary complexity or omitting necessary safeguards.
4. Explain why the chosen option is the best fit and record the comparison and the decision in the plan, specification, or review document before implementation.

This applies to architecture, algorithms, libraries, data models, delivery mechanisms, and other significant choices. Do not present a single option as the only possibility when viable alternatives exist. Make the decision independently; do not defer it to the user.

## 6. Applying the Principles

1. These requirements apply to new and modified code, including tests.
2. Implement the principles using idiomatic features of the chosen language. Use classes, inheritance, and formal interfaces where they fit the problem.
3. Every architectural decision must have an explainable purpose: protection from change, separation of responsibilities, testability, or fulfillment of a requirement.
4. Introducing a pattern, interface, or additional layer is not an improvement by itself.
5. The complexity of a solution must match the complexity of the problem.
6. If requirements conflict, analyze the alternatives with their pros and cons, choose the balanced resolution independently, and record the conflict and decision in the plan or specification.
7. Do not introduce new constraints, exceptions, or architectural conventions without a recorded rationale in the plan or specification.
8. Record problems outside the scope in the plan or review document. Their discovery does not authorize unrelated changes.

## 7. Readability and Clarity

1. Code must communicate its purpose and sequence of actions without requiring readers to reconstruct the author's hidden assumptions.
2. Prefer straightforward solutions with understandable dependencies.
3. Do not achieve brevity through ambiguity, overly dense expressions, or obscure techniques.
4. Break complex calculations and conditions into meaningful intermediate operations.
5. Understand the algorithms being used and be able to explain why they meet the requirements.
6. Organize code to help readers locate changes and assess their consequences.
7. Within the agreed scope, leave modified code clearer and easier to maintain.

## 8. Naming

1. Names must reflect the purpose, meaning, and abstraction level of the entity.
2. Use one consistent term for each concept. Give different concepts distinguishable names.
3. Names must not promise behavior that the implementation does not provide.
4. Operation names must disclose significant state changes and other side effects.
5. Significant units of measurement must be evident from the name, type, or contract.
6. Use established terminology from the problem domain, algorithms, and standard technical concepts.
7. Avoid unexplained abbreviations, jokes, meaningless suffixes, and names that require mental translation.
8. The length and precision of a name must suit its scope of use.
9. Include only the context needed for an unambiguous understanding.
10. Follow the chosen language's conventions rather than mechanically importing naming schemes from another language.

## 9. Functions and Operations

1. A function must perform one coherent operation at a defined level of abstraction.
2. Separate descriptions of business actions from the technical details of their execution.
3. Split a function when it combines independent responsibilities, contains multiple independent stages, or becomes difficult to understand.
4. Minimize parameters without moving explicit dependencies into hidden state.
5. Group related parameters into a separate concept only when they have a meaningful relationship.
6. Reconsider contracts whose parameters switch a function between different operations.
7. Prefer clear inputs and results. Mutation of supplied data must be an explicit part of the contract.
8. Separate queries from state-changing commands where possible.
9. Do not hide significant side effects behind the name of a read or check operation.
10. Express required call ordering through contracts, data, or API structure.
11. Eliminate dependencies on non-obvious prior initialization or make them explicit.
12. Each function must contain no more than 20 lines, accept no more than 3 parameters, and have no more than 2 levels of nesting. Explain and record an exception, including the analysis of alternatives, in the plan or specification before making it. Count nonempty physical lines of the body, excluding comments and the signature. Count explicitly supplied parameters, excluding Python `self` and `cls`. Nesting means nested control-flow constructs. These limits also apply to test functions.

## 10. Conditions and Control Flow

1. Conditions must communicate intent and be understandable where they are used.
2. Extract complex logical expressions into meaningful checks when doing so improves understanding.
3. Avoid double negatives and unnecessary nesting.
4. Analyze repeated branching on the same discriminator as a possible sign of a missing abstraction.
5. Choose polymorphism, pattern matching, transition tables, and other mechanisms according to the language and the expected changes.
6. A conditional construct is not a violation by itself.
7. Represent boundary conditions explicitly and verify them with tests.
8. Action ordering must not depend on hidden assumptions about the state of other components.

## 11. Comments and Formatting

1. Comments must explain reasons, constraints, significant consequences, and non-obvious decisions.
2. Before adding an explanation, consider whether names and code structure can communicate the intent.
3. Do not use comments to restate obvious actions.
4. Comments must be accurate, current, and close to what they explain.
5. Update related comments when behavior changes.
6. Preserve required legal notices.
7. Keep change history and authorship in version control rather than duplicating them in source files without a specific reason.
8. Remove commented-out unused code.
9. A TODO does not replace an agreed requirement or justify leaving a known defect.
10. Document public contracts sufficiently for correct use.
11. Format code consistently and automate formatting where possible.
12. Place related definitions where they can be studied together conveniently.
13. Give local variables the smallest necessary scope.
14. Follow the chosen language's conventions for definition ordering and formatting.

## 12. Data and Encapsulation

1. Hide internal data representations when exposing them would couple consumers to implementation details.
2. Public APIs must provide the necessary operations without requiring consumers to manage a component's internal structure.
3. Do not bypass encapsulation merely for convenience.
4. Avoid access chains that require knowledge of an internal object graph.
5. Simple data-transfer structures are valid and do not have to become behavior-rich objects.
6. Choose between data structures and objects according to the operations and expected changes.
7. An object that promises encapsulated behavior must not also require consumers to manage its internal state directly.
8. All mutation operations must preserve the constraints and invariants of the data.
9. The possibility of an absent value must be explicit in the contract.
10. Prefer immutable state where mutation is unnecessary.
11. Keep mutable state localized and give it a clear owner.

## 13. Errors and Recovery

1. Consider error scenarios when designing the contract, before implementing the main scenario.
2. Errors must be distinguishable from successful results and absent data.
3. Do not silently suppress errors or disguise them as successful execution.
4. Every handler must have a defined purpose: recover, translate the error, or propagate it.
5. Errors must contain enough context to identify their cause and origin.
6. Design error contracts around the caller's needs.
7. Translate library-specific errors at the boundary when exposing them would couple business logic to an external implementation.
8. Separate the main scenario from the technical details of error handling where possible.
9. The system must remain in a defined, valid state after an error.
10. Release resources on both normal and exceptional execution paths.
11. Choose exceptions, typed results, or other error mechanisms according to the language's idioms.
12. The book's preference for exceptions over error codes is not a mandatory requirement for every language.

## 14. Responsibilities and SOLID

1. **SRP — Single Responsibility Principle:** group code that changes for the same reason and separate code with independent reasons to change. A reason to change comes from the requirements of an actor or stakeholder group.
2. **OCP — Open-Closed Principle:** for significant directions of change, allow behavior to be added with minimal modification of stable parts.
3. **LSP — Liskov Substitution Principle:** implementations of a shared contract must be interchangeable with respect to their promised behavior.
4. **ISP — Interface Segregation Principle:** consumers must not depend on operations and details they do not need.
5. **DIP — Dependency Inversion Principle:** high-level policies must not depend on volatile low-level implementations. Organize their interactions through suitable contracts.
6. Apply these principles to modules, functions, components, and interaction protocols, not only classes.
7. An abstraction must not depend on the volatile concrete implementations it is intended to isolate.
8. Inheritance from a volatile concrete implementation requires a specific justification.
9. Stable standard types and functions do not require wrappers merely for formal compliance with DIP.
10. Do not automatically create an interface for every class or function.

## 15. Component Organization

1. A component must contain cohesive functionality and have a clear purpose.
2. **REP — Reuse/Release Equivalence Principle:** a reusable component must have an identified version and a coherent release scope.
3. **CCP — Common Closure Principle:** group elements that change for the same reasons into the same component.
4. **CRP — Common Reuse Principle:** consumers must not acquire dependencies on large sets of unrelated capabilities to use a small part.
5. **ADP — Acyclic Dependencies Principle:** the component dependency graph must not contain cycles.
6. **SDP — Stable Dependencies Principle:** components whose modification affects many consumers must not depend on components designed to change easily and frequently.
7. **SAP — Stable Abstractions Principle:** stable components must provide sufficient extension points through stable contracts.
8. Define component boundaries with change, use, testing, and release in mind.
9. Consider conflicts between these goals explicitly. Neither maximum component size nor minimum component size is a universal objective.
10. Do not create a shared module merely because unrelated entities are convenient to place together.
11. Dependency metrics may be used diagnostically. Their values are not independent proof of quality.

## 16. Architectural Boundaries

1. The architecture must make the system's purpose and main use cases understandable.
2. Separate business rules from delivery, storage, presentation, and integration mechanisms.
3. Source code dependencies across architectural boundaries must point toward higher-level policies.
4. The direction of control flow must not force a violation of dependency direction.
5. Inner components must not know the names or details of volatile outer implementations.
6. Business rules must not depend on HTTP, SQL, ORMs, user interfaces, or external providers' SDKs.
7. Pass explicitly defined data across boundaries according to the receiving contract's needs.
8. Translate external data structures at boundaries rather than automatically spreading them throughout the system.
9. Do not merge persistence models, business entities, and presentation models merely because their fields look similar.
10. Business rules must be testable without a real server, user interface, or database.
11. Determine the number of layers and components from the boundaries needed. No fixed number of layers is required.
12. Evaluate the implementation cost of each new boundary and the consequences of omitting it.
13. A partial boundary is acceptable as a deliberate decision with understood limitations.
14. Enforce boundaries through language features, module systems, or automated checks where possible.
15. Directory separation without dependency restrictions is not sufficient architectural isolation.

## 17. Business Rules, Use Cases, and Presentation

1. Separate general domain rules from the action sequences of a particular application.
2. A use case must describe required inputs, results, and interactions with business rules.
3. A use case must not depend on whether it is invoked through a web interface, a command line, or another mechanism.
4. Separate presentation and formatting rules from the calculation of business results.
5. Keep environment-interaction code that is difficult to test as simple as possible.
6. Move testable logic into components that can be tested independently of the environment.
7. Data-access contracts must express application needs and do not have to mirror table structures.
8. Organize the project to help readers locate business capabilities as well as technical file categories.

## 18. Dependency Construction and External Tools

1. Separate the construction and wiring of primary infrastructure dependencies from the execution of business use cases.
2. Provide a clear composition point for application components.
3. Business components must not locate their own dependencies in a global environment.
4. Use factories and dependency injection where control over construction or implementation selection is needed.
5. A dependency injection container is not mandatory.
6. Integrate third-party libraries through limited, understandable integration points.
7. Verify the relied-upon behavior of significant external contracts with appropriate checks.
8. Verify compatibility at the relevant boundary when updating a dependency.
9. Make close coupling to a framework a deliberate decision supported by a recorded analysis of pros and cons in the plan or specification.
10. In hardware-dependent or platform-specific systems, separate portable logic from hardware and platform details.

## 19. Duplication and Abstractions

1. Eliminate genuine duplication of knowledge and rules.
2. Before combining similar code, determine whether it should change together.
3. Do not automatically combine coincidentally similar fragments with different reasons to change.
4. A shared implementation must not couple independent use cases.
5. Repeated fields in different models are acceptable when the models represent different contracts and protect architectural boundaries.
6. An abstraction must simplify use or localize a significant change.
7. Do not build a general-purpose framework without confirmed consumers and use cases.
8. Derive generality from working solutions.
9. Reconsider unnecessary intermediate layers and meaningless wrappers.
10. Before deleting apparently unused code, account for public APIs, registration, dynamic calls, and other language mechanisms.

## 20. Testing

1. Preserve the existing requirement to write tests before implementation.
2. Derive tests from agreed requirements and contracts.
3. A new test must detect the absence of the required behavior. An unrelated environment failure does not demonstrate its usefulness.
4. Each test function must verify one coherent concept.
5. Multiple assertions are acceptable when they jointly verify that concept.
6. Tests must be fast, independent, repeatable, and unambiguous.
7. Determining test success must not require manually reading logs.
8. Test code must be understandable and maintainable.
9. Cover the main scenario, boundary conditions, special cases, and specified errors.
10. Implementation simplicity alone is not a reason to omit a necessary check.
11. When a defect is found, investigate related scenarios and neighboring boundary conditions.
12. Use failure and coverage reports to find patterns and gaps.
13. Test business rules through stable contracts without making them depend on the user interface.
14. Integration tests must verify real external boundaries. Test doubles do not replace that verification.
15. Internal restructuring without a behavior change must not unnecessarily break large numbers of tests.
16. Do not weaken, delete, or disable tests merely to obtain a passing result.
17. When expected behavior is uncertain, analyze the alternatives, choose the balanced resolution independently, and record it in the specification.
18. Special testing mechanisms must not create an unauthorized bypass of restrictions in the production system.
19. All unit tests must be runnable with one documented command.
20. Coverage does not replace verification of assertion correctness and scenario completeness. Both line coverage and branch coverage must be 100% across the entire project, as required in Section 3.

## 21. Concurrency and Multithreading

1. Separate concurrency management from core business logic.
2. Minimize shared mutable state.
3. Prefer independent data processing and immutable values where they fit the problem.
4. Define access and synchronization rules for shared state explicitly.
5. Thread safety of individual operations does not prove the safety of a sequence of operations.
6. Treat a condition check and its subsequent mutation as one operation when concurrent interference is possible between them.
7. Critical sections must be sufficient for correctness and as small as practical.
8. Use established concurrency facilities and understand their guarantees.
9. Analyze nested locks and resource acquisition order for possible deadlocks.
10. Account for starvation, busy waiting, and failures to make progress.
11. Design orderly shutdown, resource release, and termination of waiting in advance.
12. Do not dismiss intermittent failures as random without investigating their cause.
13. Test concurrent behavior under different configurations and on supported platforms.
14. Repeated successful runs do not prove the absence of races.
15. Test delays and instrumentation must not accidentally enter the production implementation.

## 22. System Evolution and Refactoring

1. Make structural changes in small, verifiable steps.
2. Refactoring must preserve agreed behavior.
3. If tests are insufficient for a safe change, add the necessary checks first.
4. Behavior changes and structural transformations must be distinguishable during review.
5. Run the relevant checks after each significant step.
6. Refine the architecture as information becomes available. The initial plan is not immutable.
7. Defer technical decisions only while doing so preserves useful options and does not obstruct requirements.
8. Consider the cost of future changes when choosing a current solution.
9. Modularity does not automatically require separate processes.
10. Extracting services must be justified by development, operational, or deployment requirements.
11. Network communication must not be treated as a cost-free replacement for a function call.
12. Microservices do not remove the need to manage dependencies and internal component structure.

## 23. Performance and Operational Requirements

1. The architecture must account for agreed latency, throughput, resource, and deployment requirements.
2. Do not introduce concurrency or additional components based on unverified assumptions about speed.
3. Optimize based on measurements or an established constraint.
4. Define a verifiable objective for an optimization.
5. Verify correctness and the achieved result after optimization.
6. Localize specialized optimizations where possible.
7. Make configuration decisions at an appropriate level and pass them to components explicitly.
8. The build must be reproducible and runnable with a simple documented command.
9. Components released to external consumers must have clear versions and descriptions of significant changes.
10. Consider maintainability and deployment simplicity alongside current program behavior.

## 24. Quality Validation by the Orchestrator

In addition to the existing workflow, define applicable checks for every subtask:

1. Implementation matches the agreed specification.
2. Contracts, results, and errors are correct.
3. Component responsibilities match their reasons to change.
4. Architectural boundaries and dependency direction are respected.
5. No new cyclic or artificial dependencies have been introduced.
6. Names and action sequences are understandable.
7. New abstractions and external dependencies are justified.
8. State, synchronization, and resource release are correct.
9. Test scenarios are sufficient and the coverage report is trustworthy.
10. Required automated checks pass.
11. Affected documentation is current.
12. No unapproved changes have been made.
13. Asynchronous and streaming behavior is correct: event ordering, retention of an event published before the first subscriber, no events after the terminal state, resource release, resubscription, and both fast and slow producers are covered.
14. Bulk operations define count and size limits, partial-failure semantics, result ordering, total-failure behavior, and resource bounds; one failing item does not block the others.
15. When one contract is exposed through multiple delivery surfaces, at least one test proves that those surfaces agree on semantics and serialization.
16. Test-first evidence is honest: a test commit records an observed red result, and tests added after implementation only to close coverage are separate, clearly labelled, and not presented as preceding tests.
17. The project defines an explicit coverage gate, measures meaningful coverage including branches, enforces the gate automatically, and does not exclude first-party implementation to inflate the result. Coverage does not replace correct assertions or complete scenarios.

Review findings must explain a concrete risk or violation. A formal preference for a different style, unrelated to the agreed rules, is not sufficient grounds to require rework.

Merge only after tests pass, review is complete, and the subtask's validation criteria have been verified, as required by the existing workflow.

Project documentation may define additional mandatory gates and checklists. They extend these rules and do not replace them.

## 25. Commit Policy

### 25.1. Scope and Commit Size

1. Use Conventional Commits. Unless the project documents another language, write the type, scope, and description in English. These rules apply to every implementation language.
2. Make each commit a small, coherent step with one explainable purpose. Choose boundaries by meaning rather than a fixed number of files or lines.
3. Separate unrelated features, fixes, refactoring, formatting, and dependency updates. Include directly related documentation and necessary lockfile updates with the change they describe.
4. When the project requires test-first work, preserve the sequence in Section 25.3. A test-first commit and its subsequent implementation are deliberate separate steps within one task.
5. Never include another contributor's unrelated changes, secrets, credentials, private business documents, local configuration, or temporary build/test output. Deliberate fixtures and generated artifacts require a clear project purpose and appropriate handling of sensitive data.

### 25.2. Message Format

Use this structure; square brackets indicate optional elements:

```text
<type>[optional scope][!]: <description>

[optional body]

[optional footers]
```

Use a lowercase type and a concise, consistent scope when it helps identify the affected capability. Scopes describe areas such as `auth`, `ingestion`, `search`, `api`, or `web`; they are examples, not a mandatory fixed list.

| Type | Purpose |
|---|---|
| `feat` | Add user-visible behavior or a capability |
| `fix` | Correct a defect |
| `test` | Add or change tests without implementing production behavior |
| `refactor` | Restructure code without changing behavior |
| `perf` | Improve performance |
| `docs` | Change documentation |
| `style` | Change formatting without changing behavior |
| `build` | Change build tooling, packaging, or dependencies |
| `ci` | Change continuous integration configuration |
| `chore` | Perform maintenance not covered by a more precise type |
| `revert` | Revert an earlier change |

1. Write the description in imperative form, such as `reject expired invitations`. Do not end the subject with a period.
2. Keep the subject concise; aim for roughly 50 characters when practical. Clarity takes precedence over this soft target, including the type and scope prefix. This is not a hard length gate.
3. Avoid vague subjects such as `update code`, `fix stuff`, `changes`, or `WIP`.
4. For nontrivial changes, use a body separated by a blank line to explain the problem, resulting behavior, reasons, and material tradeoffs. Do not merely repeat the diff.
5. Keep prose lines readable and wrap them where practical, preserving URLs and other text that should not be split.
6. Reference only real issues or tasks. Do not use issue-closing footers unless the commit actually resolves the referenced issue.
7. Mark incompatible public contract changes with `!` or a `BREAKING CHANGE:` footer. Explain the incompatibility and the required migration or user action. This applies to public APIs, command-line interfaces, configuration, event contracts, and persisted data contracts where relevant.
8. Do not invent authorship, reviewers, sign-offs, test results, or co-author trailers. Respect existing repository identity and signing settings; do not silently change them.

Examples of valid subjects:

```text
test(parser): cover denied input
feat(auth): enforce token expiry
fix(api): reject missing identifiers
refactor(ingestion): isolate text extraction
docs(workflow): document commit rules
feat(api)!: require an organization identifier
```

### 25.3. Test-First History

1. When the project requires tests before implementation, write and run the relevant tests first. Confirm that they fail because the required behavior is absent, rather than because of an unrelated environment problem.
2. Commit the tests first on the working branch using `test(<scope>): ...`. In the body, identify the expected failing cases and record the actual command and observed outcome. Do not describe this step as passing validation.
3. Implement the change in a subsequent commit, then run the appropriate checks and fix failures until they pass. A newly required behavior uses `feat`; correction of an existing defect uses `fix`.
4. Expected-red commits are allowed only as intermediate steps on working branches. Unrelated failures must be investigated and must not be disguised as expected TDD failures.
5. Record the actual final validation in the implementation commit body or review record. Distinguish automated tests, coverage checks, manual checks, and checks that could not be run.
6. Before integration, the reviewed branch tip and the resulting target revision must pass all checks required by the project, including its coverage gate. A historical expected-red commit does not waive this requirement.
7. Tests added after implementation only to close coverage must be committed separately after the implementation as `test(...)` and labelled honestly. Do not present them as preceding the implementation.
8. When the project requires separate test-first commits, preserve their chronological evidence. Do not squash tests and implementation together or rewrite the sequence to make implementation appear to precede tests.
9. Documentation-only tasks do not require artificial failing implementation tests. Follow the existing planning, specification, and document-verification requirements.

### 25.4. Review the Exact Commit

Before creating a commit:

1. Verify the current repository, branch, and worktree. Commit only within the authorized branch and ownership boundaries.
2. Inspect `git status --short` and the relevant unstaged diff. Stage only intended paths or hunks; do not stage everything without reviewing its contents.
3. Inspect `git diff --cached` and `git diff --cached --stat`. Confirm that the staged content matches the intended message and contains no unrelated or sensitive data.
4. Run `git diff --cached --check` and the checks appropriate to the change. Apply the documented expected-red handling only to a test-first step.
5. Confirm that the staged content is safe to publish in the public repository: no secrets, credentials, personal data, private documents, large binaries, or generated local output.
6. Do not bypass hooks or suppress failed checks to conceal a problem. Report checks that are unavailable instead of claiming they passed.
7. Create the commit, then inspect `git show --stat HEAD` and the remaining working-tree changes. Report the commit identifier and validation honestly.

### 25.5. Integration and History

1. Integrate one coherent change at a time through a pull request, in a deliberate order, and verify the combined result after each integration. Use the history strategy documented by the project and preserve required test-first evidence and the review gate.
2. Use a meaningful Conventional Commit pull-request title that describes the integrated task rather than a generic merge operation. The merge commit must preserve the individual commits of the pull request.
3. Do not rewrite published or shared history, and do not remove required test evidence merely to make history shorter. Use merge commits as documented in Section 4.4; squash merging and rebase merging are prohibited for shared integration because they destroy test-first commit evidence or rewrite shared history.
4. After integrating a pull request, verify the combined result before integrating the next one. Do not integrate a pull request whose head is known to fail required checks.
5. Correct a defect already merged into shared history with a follow-up fix or an explicit revert. Revert messages must identify the reverted commit and explain why it is being reverted.
6. Never force-push shared branches, overwrite other contributors' work, or amend their commits. Any history rewrite must remain within explicit user authorization and preserve the required evidence.
7. Commit, push, open pull requests, and merge reviewed task pull requests only within the user's existing authorization. The owner's decision to adopt this GitHub pull-request workflow authorizes publishing task branches and pull requests in this public repository, configuring the required CI checks and branch protection for it, and merging reviewed task pull requests into the current integration branch. Merging the integration branch into `main`, publishing releases, or changing repository settings beyond the documented workflow requires explicit owner authorization unless already granted.

### 25.6. Basis of the Policy

The message syntax follows [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/). Logical change boundaries, imperative descriptions, concise subjects, and whitespace checks draw on [Git's contribution guidance](https://git-scm.com/docs/SubmittingPatches). [GitHub's merge documentation](https://docs.github.com/en/pull-requests/reference/pull-request-merges) explains which strategies preserve individual commits.

Project-specific requirements, such as coverage thresholds, integration strategy, and preservation of individual commits, belong in the project's contributing documentation. They may be stricter than this policy but must not contradict it.

## 26. Scenario evaluation and continuous improvement

1. Before implementing a behavior change, identify the evaluated scenarios and the criteria they must satisfy: correctness, completeness, effectiveness, speed/latency, resource or cost bounds, source honesty, refusal/error behaviour, reliability, and where relevant accessibility and safety.
2. Maintain a scenario catalog with inputs, reference expectations, metrics, and thresholds. Cover the main path, boundaries, refusal or absence of data, and regressions.
3. Require two evaluation levels: a fast deterministic run that is mandatory in `make check` and `make check-worker`, and a heavy real-stack run `make evaluate` that writes a saved Markdown report.
4. A score below an agreed threshold or a regression is a red gate: it blocks merge until the cause is analyzed, remediation measures are implemented, and a repeated run passes.
5. Improving one metric must not degrade other metrics below their thresholds. It is prohibited to weaken thresholds, tests, or coverage exclusions to obtain a green result.
6. Every report records the command, environment, measured values, thresholds, and limitations. Unverified quality claims are not allowed.
7. The orchestrator verifies the scenario evaluation gate as part of review.

## 27. Product Changelog and Release Notes

1. Every merged user-visible release change — a new noticeable capability, a major interface or workflow change, or a change to plans, credits, or availability — must update `backend/atlas_backend/domain/changelog.py` in the same task or immediately after merge. Internal-only, infrastructure, refactoring, test-only, and minor housekeeping changes must not be added to the product changelog.
2. Each changelog entry must provide complete and accurate `ru` and `en` title, summary, and items, a unique kebab-case id, a release date, and strict newest-first ordering.
3. Corresponding domain and HTTP changelog tests must be updated for every entry change, and 100% line and branch coverage must be preserved.
4. X publishing follows `docs/x-changelog-publishing-standard.md` and `tools/x_changelog_approved.json`. Only approved major public entries may be published, and unapproved entries must never be published automatically.
