Feature: Scripts ask units for values through the shared gateway
  A script calls Party.callPartyNative with a unit's four-character
  channel. A registered channel answers; anything else gets the game's own
  answer, 0 for an op it does not know.

  Scenario: Channels and the verified entry
    Then the gateway check "channels_are_four_printable_characters" holds
    And the gateway check "the_point_is_verified_for_xiii_only" holds

  Scenario: An unknown channel is retail, a registered one answers
    Then the gateway check "an_unknown_channel_is_retail_and_a_registered_one_answers" holds

  Scenario: The first unit hooks the gateway, a second one chains, both leave cleanly
    Then the gateway check "open_installs_once_and_a_second_unit_chains" holds

  Scenario: A failed open leaves nothing hooked or registered
    Then the gateway check "a_failed_open_leaves_nothing" holds
    And the gateway check "open_off_the_game_has_no_detour" holds
