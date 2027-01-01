# frozen_string_literal: true

require 'minitest/autorun'
require_relative 'pr_rules'

class PrRulesTest < Minitest::Test
  BODY = "## What changes\r\n\r\nCloses #12\r\n\r\n- [x] Tests cover the change\r\n- [X] No secrets\r\n"

  def check(title: 'fix: keep the body byte for byte', body: BODY, files: [], base: 'develop',
            head: 'feature/12-body', own: true)
    PrRules.check(title: title, body: body, files: files, base: base, head: head, own: own)
  end

  def test_a_pull_request_that_follows_the_rules
    assert_empty check.errors
    assert_empty check.warnings
  end

  def test_titles
    assert_empty check(title: 'build(deps): bump a crate').errors
    assert_empty check(title: 'feat!: drop an option').errors
    assert_equal 1, check(title: 'Fix the body').errors.size
    assert_equal 1, check(title: 'fix:no space').errors.size
  end

  def test_the_issue_has_to_be_linked
    assert_equal 1, check(body: BODY.sub('Closes #12', 'Closes #')).errors.size
    assert_equal 1, check(body: BODY.sub('Closes #12', 'Related to #12')).errors.size
  end

  def test_the_checklist_has_to_be_there_and_ticked
    assert_equal 1, check(body: BODY.sub('[x]', '[ ]')).errors.size
    assert_equal 1, check(body: 'Closes #12').errors.size
  end

  def test_only_releases_and_hotfixes_go_into_main
    assert_empty check(base: 'main', head: 'hotfix/0.1.1').errors
    assert_equal 1, check(base: 'main').errors.size
    assert_equal 1, check(base: 'main', head: 'hotfix/0.1.1', own: false).errors.size
  end

  def test_a_release_and_the_way_back_need_no_issue_or_checklist
    assert_empty check(body: '', base: 'main', head: 'release/0.1.0').errors
    assert_empty check(body: '', head: 'main').errors
    assert_equal 2, check(body: '', head: 'main', own: false).errors.size
    assert_equal 2, check(body: '', base: 'main', head: 'hotfix/0.1.1').errors.size
  end

  def test_a_screen_change_without_the_design_is_only_a_warning
    view = 'apps/macos/Sources/MainView.swift'

    assert_equal 1, check(files: [view]).warnings.size
    assert_empty check(files: [view]).errors
    assert_empty check(files: [view, 'design/prototype/Main.dc.html']).warnings
    assert_empty check(files: ['apps/macos/Sources/MockecaApp.swift']).warnings
  end
end
