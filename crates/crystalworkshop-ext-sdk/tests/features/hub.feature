Feature: Shared hook points
  Several units use one game function: the first one hooks it, every later
  one registers behind it through the process's shared section. Anything
  unexpected at the function fails closed; nothing is ever stacked.

  Scenario: Two units share one hook point
    Then the hub check "the_first_unit_installs_and_a_second_one_chains" holds
    And the hub check "nobody_answers_and_the_original_runs" holds

  Scenario: Keys, capacity and registration order
    Then the hub check "exclusive_keys_and_capacity" holds
    And the hub check "every_point_record_can_be_taken" holds

  Scenario: Either unit can leave first
    Then the hub check "unload_order_keeps_the_survivor_working" holds
    And the hub check "a_stale_owner_is_replaced" holds

  Scenario: Another build, another layout or an unpinned unit installs nothing
    Then the hub check "foreign_bytes_and_another_layout_fail_closed" holds
    And the hub check "a_unit_that_cannot_be_pinned_installs_nothing" holds

  Scenario: The section, the point names and the record layout
    Then the hub check "the_live_table_is_one_per_thread_off_the_game" holds
    And the hub check "points_have_names_and_errors_read_well" holds
    And the hub check "the_layout_is_fixed" holds
