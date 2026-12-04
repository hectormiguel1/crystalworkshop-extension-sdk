Feature: Main-menu entries
  A unit adds rows to the game's main menu (the pause menu in XIII) through
  the SDK's menu module. Choosing a mod row runs the unit's function and
  never reaches the game's own decide code, which marks a command as seen
  in the save's progress data. Retail rows behave exactly as before.

  Scenario Outline: An entry in every game
    Given a fake <game> game with a menu entry "Hello"
    When the game opens its main menu with <retail> rows
    Then the last row is the entry
    When the player highlights the entry
    Then the help line shows "Says hello."
    When the player chooses the entry
    Then a notice window says "Hello from the menu feature"
    And nothing reached the save write
    When the player chooses row 0
    Then the game's own decide ran for command 0

    Examples:
      | game   | retail |
      | XIII   | 10     |
      | XIII-2 | 14     |
      | LR     | 10     |

  Scenario: Two units share the patches and the rows
    Given a fake XIII-2 game with a menu entry "Hello"
    When another unit adds a menu entry "Other"
    Then the patches were written once
    And a third entry is refused because all 2 mod rows are taken
    When the game opens its main menu with 14 rows
    Then the menu has 16 rows

  Scenario: Another build is refused before anything is written
    Given a fake XIII game whose build stamp differs
    When a unit adds a menu entry "Hello"
    Then it is refused at "PE TimeDateStamp" and nothing was written

  Scenario: The game keeps its own help while its sub-list is open
    Given a fake XIII game with a menu entry "Hello"
    When the game opens its main menu with 10 rows
    And the player highlights the entry
    And the sub-option list has the cursor
    Then the game's own help line ran

  Scenario: Each profile proves its build with derived retail bytes
    Then every profile derives the documented call bytes and help slot values
    And the mod rows are 6 in XIII, 2 in XIII-2 and 6 in LIGHTNING RETURNS

  Scenario: Labels, help and notice texts are checked
    Given a fake XIII game with a menu entry "Hello"
    Then empty, long, non-ASCII and barred texts are refused with their reasons

  Scenario: Units edit and remove only their own entries
    Given a fake XIII-2 game with a menu entry "Hello"
    When another unit adds a menu entry "Other"
    Then the other unit cannot edit or remove the first entry
    And it edits its own help, and the menu shows it
    And removing its entry frees the row and a stale choice does nothing

  Scenario: A panicking entry and a full list are contained
    Given a fake XIII game with a panicking menu entry
    Then a full list skips the entry with a warning
    And choosing the entry contains the panic and writes nothing
    And malformed dispatch events are ignored

  Scenario: Sub-states, gates and disabled rows leave the game in charge
    Then XIII's disabled mod row and option list, XIII-2's character pick and LIGHTNING RETURNS' closed gate pass to the game

  Scenario: Every check fails closed and restores what it wrote
    Given a fake XIII game
    Then a missing table, a failed pin and a failed write leave the retail bytes
    And another mod's patch, a moved global and a short image are refused
    And a later unit refuses when the owner's patches were replaced
    And a foreign entry detour at a called function is accepted

  Scenario: The shared table
    Then the table checks its layout and game, caps its records and rotates its messages
    And its lock is exclusive across threads
    And games without a profile are refused

  Scenario: Outside the game nothing is patched
    Then without a fake game every menu call reports it is not inside the game
