Feature: The steps every unit's init and shutdown share
  A unit names itself in its log lines, verifies its site tables, writes
  its patches all or nothing and restores them at shutdown, opens its
  per-save store and registers its settings provider through the SDK.

  Scenario: The lifecycle statics log through the host and follow the save slot
    Then the lifecycle log drops lines without a host and its save handler reaches the store

  Scenario: Patches are written all or nothing and restored while they are the unit's
    Then a written group is restored, leaving another writer's bytes
    And a failed write rolls its group back and names the site
    And a site that cannot be put back is logged

  Scenario: Site tables are verified with the unit's log lines
    Then a passing table logs nothing and a changed site shows what was found
    And another component's detour is accepted and logged with the scope

  Scenario: The per-save store opens on the host's services
    Then the store opens with the host's slot count and its save events
    And refused services say what lasts for the session

  Scenario: The settings provider is registered or the reason logged
    Then the provider is registered, refused or missing its service

  Scenario: The fake image for unit tests
    Then the fake image is seeded from site tables and fails chosen writes
