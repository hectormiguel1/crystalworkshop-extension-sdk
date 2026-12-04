Feature: Units skin windows and banners and serve texts through the shared UI layer
  A unit gives its own message windows and banners its colours and serves
  its own text keys. Every other window and banner keeps or regains the
  game's colours, and colours another mod wrote are never overwritten.

  Scenario: Two mods skin their own windows
    Then the ui check "two_units_skin_their_own_windows_and_a_third_stays_retail" holds
    And the ui check "the_first_registered_skin_wins_for_one_name" holds

  Scenario: A retail window after a mod window looks retail
    Then the ui check "the_syswin2_predicate_picks_the_layout" holds
    And the ui check "names_match_on_their_sixteen_bytes" holds

  Scenario: Another mod's colours are never overwritten
    Then the ui check "another_mods_colours_are_never_overwritten" holds
    And the ui check "the_painter_has_bounded_room" holds
    And the ui check "recolour_keeps_alpha_and_relative_brightness" holds

  Scenario: Banner skins follow the banner key
    Then the ui check "banner_skins_follow_the_banner_key" holds
    And the ui check "banners_can_be_shown_from_native_code" holds

  Scenario: A served key shows the unit's text in the game's language
    Then the ui check "served_keys_get_the_units_text" holds
    And the ui check "served_prefixes_never_overlap" holds

  Scenario: The first unit hooks the layer and a second one chains
    Then the ui check "open_installs_the_points_once_and_a_second_unit_chains" holds
    And the ui check "records_and_errors_read_well" holds

  Scenario: Install fails closed on another build
    Then the ui check "the_profile_is_verified_for_xiii_only" holds
    And the ui check "install_fails_closed_on_another_build" holds
    And the ui check "the_live_layer_is_absent_off_the_game" holds
