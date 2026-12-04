@datalog
Feature: Mod entries in the Datalog
  A unit adds its own entries to FINAL FANTASY XIII's Datalog. The retail
  Datalog shows them like its own: the category row, the NEW badges, the
  "Datalog updated" notice and one more page per unlock. The game's save is
  never written: the entries' state follows the save slot in host storage.

  Scenario: A mod page unlock shows NEW and the notice, and the save stays unchanged
    Given a FINAL FANTASY XIII Datalog with the Crucible's analect of 5 pages
    And the Datalog command is unlocked
    When a script unlocks "atc_1050#3"
    Then the "Datalog updated" notice was posted 1 time
    And the pause menu shows NEW
    And the Datalog lists category 5 with NEW
    And entry "atc_1050" shows the pages "$atc_1050p2"
    And the save is unchanged
    And the datalog check "a_mod_page_unlock_shows_new_and_the_notice" holds
    And the datalog check "native_unlocks_post_the_notice" holds
    And the datalog check "reading_clears_new" holds

  Scenario: Pages reveal in key order whatever the clear order
    Given a FINAL FANTASY XIII Datalog with the Crucible's analect of 5 pages
    When a script unlocks "atc_1050#4"
    And a script unlocks "atc_1050#1"
    Then entry "atc_1050" shows the pages "$atc_1050p0, $atc_1050p3"
    And the "Datalog updated" notice was posted 0 times
    And the save is unchanged
    And the datalog check "pages_reveal_in_key_order" holds
    And the datalog check "unlock_lock_and_close" holds

  Scenario: Two units supply entries and the second adopts the owner's patches
    Given a FINAL FANTASY XIII Datalog with the Crucible's analect of 5 pages
    When a second unit registers its category 15 entry "atc_9001"
    And a script unlocks "atc_9001#1"
    Then the Datalog lists category 15 with NEW
    And the save is unchanged
    And the datalog check "two_units_share_the_patches" holds
    And the datalog check "retail_and_the_owners_patches_pass" holds

  Scenario: A category 15 claim by a second unit is refused
    Given a FINAL FANTASY XIII Datalog with the Crucible's analect of 5 pages
    When a second unit registers its category 15 entry "atc_9001"
    Then a third unit's category 15 entry "atc_9002" is refused
    And the datalog check "a_second_claim_on_15_is_refused" holds
    And the datalog check "registration_rules" holds
    And the datalog check "refused_entries_are_logged" holds

  Scenario: Loading a slot restores that slot's pages and a new game clears
    Then the datalog check "loading_a_slot_restores_its_pages" holds
    And the datalog check "a_new_game_clears" holds
    And the datalog check "the_adapter_keeps_state_per_slot" holds

  Scenario: The debug path and an unregistered page name leave retail behaviour
    Given a FINAL FANTASY XIII Datalog with the Crucible's analect of 5 pages
    When a script unlocks "atc_0920#1"
    Then the "Datalog updated" notice was posted 0 times
    And the save is unchanged
    And the datalog check "debug_and_unregistered_names_stay_retail" holds
    And the datalog check "decisions_answer_only_registered_entries" holds
    And the datalog check "page_names_parse_strictly" holds

  Scenario: Category 8 does not light Events
    Then the datalog check "category_8_never_lights_events" holds

  Scenario: Without the unit the Datalog is retail and the save untouched
    Then the datalog check "without_the_unit_the_datalog_is_retail" holds

  Scenario: Another build, a foreign patch or another game writes nothing
    Then the datalog check "foreign_bytes_fail_closed" holds
    And the datalog check "other_games_are_unsupported" holds
    And the datalog check "pin_section_and_write_failures_write_nothing" holds
    And the datalog check "a_missing_record_turns_its_entry_off" holds
    And the datalog check "shutdown_removes_the_units_entries" holds
    And the datalog check "errors_read_well" holds
