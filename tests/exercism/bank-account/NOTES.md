# Bank Account

Subject: Games & Simulation

A bank account that can be opened, closed, paid into and drawn from, by many tasks at once, without its balance going wrong.

Adapted from Exercism problem-specifications (MIT), exercises/bank-account.

## Choices

- Adapted: the exercise asks for a mutable account object whose methods change its balance, safely under concurrent calls. Nomi values are immutable, so the balance is the state of an `Actor` (`std::actors`), a task that applies one change at a time. Each operation sends its change to the actor and waits for the answer. Two tasks never touch the balance, so there is nothing to lock.
- `Account` is an opaque type over the actor, `Actor<Option<Int>>`, and the operations are its functions (`Account.deposit(account, 1)`). The balance is `None` while the account is not open. Code outside the file cannot take it apart.
- `Account.new(owner)` makes an account that is not open yet, with its actor under `owner`: a `concurrent` block's scope in the tests, or a supervisor in a program. The account works until its owner ends.
- Each operation is one `Actor.get_and_update`, which runs a pure function, `opened`, `closed`, `deposited` or `withdrawn`, on the balance in the actor and keeps its result, or keeps the balance when it refuses. Its function answers `Ready` with the answer and the next balance: an operation never waits for the balance to change. The checks come in the canonical order: not open, then a non-positive amount, then an amount above the balance. The actor runs one change at a time, so a withdrawal checks the balance it changes.
- The four canonical errors are an `Error` enum with an `impl Display` giving the canonical messages, which one test checks.
- The canonical cases are lists of operations ending in the one whose result is expected. The test file's `replay` runs a case's operations as `Step`s on a new account in a `concurrent` block, stopping at the first refused one, and then asks the balance, so each row is the operations before the final balance check and the expected `Result<Int, Error>`. A case that ends in a refused operation never reaches the balance check.
- The 16 sequential cases are one `subtests` table named by the description column. "Can handle concurrent transactions" is its own test: 1000 tasks (100 running at once, `Task.spawn_all`) each deposit 1 and withdraw 1, and the balance is 0 after.

## Friction

None.
