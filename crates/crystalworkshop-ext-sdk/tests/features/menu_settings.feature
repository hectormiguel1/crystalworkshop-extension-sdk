Feature: Settings rows in the games' Configuration lists
  The Configuration lists of FINAL FANTASY XIII, XIII-2 and LIGHTNING
  RETURNS are Crux's shared Mod Settings menu, fed by settings! providers
  (one per game). add_setting is kept for older units: it refuses every
  game, writes nothing and points the unit to a provider.

  Scenario Outline: Every game uses settings providers
    Given a fake <game> game for settings rows
    When a unit adds a toggle setting
    Then it is told to use a settings provider for game <id>
    And the game takes no settings rows for game <id>

    Examples:
      | game   | id |
      | XIII   | 1  |
      | XIII-2 | 2  |
      | LR     | 3  |

  Scenario: Another game and the retired row API
    Then a setting for another game is refused as unsupported
    And the retired settings row API keeps its types
