Feature: Game progress follows the save slot
  "Finished" is the clear save the game writes after the ending, latched
  per slot in host storage; the game's saves are only read through their
  events, never written.

  Scenario: What a clear save is
    Then the progress check "the_clear_save_is_the_last_save_point_at_the_rolled_back_scenario" holds

  Scenario: A plain clear save
    Then the progress check "a_plain_clear_save_latches_finished_for_its_slot" holds

  Scenario: A later save elsewhere stays finished, a new game clears it
    Then the progress check "a_later_save_elsewhere_stays_finished_and_a_new_game_clears_it" holds

  Scenario: A clear save made before the mod latches when it is loaded
    Then the progress check "an_old_clear_save_without_a_record_latches_on_load" holds

  Scenario: The latch, its record and the verified getters
    Then the progress check "the_latch_and_the_record" holds
    And the progress check "an_unknown_event_reaches_the_store_unchanged" holds
    And the progress check "the_getters_are_verified_for_xiii" holds
