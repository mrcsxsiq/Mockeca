# frozen_string_literal: true

require 'minitest/autorun'
require_relative 'approvals'

class ApprovalsTest < Minitest::Test
  OWNER = 'maintainer'
  HEAD = 'abc'

  def review(user, state: 'APPROVED', commit: HEAD)
    { 'user' => user, 'state' => state, 'commit_id' => commit }
  end

  def missing(*reviews, author: OWNER)
    Approvals.missing(reviews: reviews, author: author, owner: OWNER, head: HEAD)
  end

  def run_of(name, conclusion, id: 1)
    { 'id' => id, 'name' => name, 'conclusion' => conclusion }
  end

  def check(name, conclusion, id: 1, app: 'github-actions')
    run_of(name, conclusion, id: id).merge('app' => app)
  end

  def green
    [run_of('CI', 'success'), run_of('PR rules', 'success'), run_of('CodeQL', 'success')]
  end

  def passed?(runs: green, checks: [], author: OWNER)
    Approvals.passed?(runs: runs, checks: checks, author: author)
  end

  def test_the_maintainer_needs_only_the_bot
    assert_equal [Approvals::BOT], missing
    assert_empty missing(review(Approvals::BOT))
  end

  def test_anybody_else_needs_the_bot_and_the_maintainer
    assert_equal [OWNER], missing(review(Approvals::BOT), author: 'dependabot[bot]')
    assert_equal [Approvals::BOT], missing(review(OWNER), author: 'someone')
    assert_empty missing(review(Approvals::BOT), review(OWNER), author: 'someone')
  end

  def test_a_new_commit_drops_the_approval
    assert_equal [Approvals::BOT], missing(review(Approvals::BOT, commit: 'old'))
  end

  def test_the_latest_decision_counts_and_a_comment_is_not_one
    asked = review(Approvals::BOT, state: 'CHANGES_REQUESTED')
    comment = review(Approvals::BOT, state: 'COMMENTED')

    assert_equal [Approvals::BOT], missing(review(Approvals::BOT), asked)
    assert_empty missing(review(Approvals::BOT), comment)
  end

  def test_only_approvals_of_older_commits_are_stale
    old = review(Approvals::BOT, commit: 'old')
    reviews = [old, review(OWNER), review('someone', commit: 'old'),
               review(OWNER, state: 'COMMENTED', commit: 'old')]

    assert_equal [old], Approvals.stale(reviews: reviews, owner: OWNER, head: HEAD)
  end

  def test_a_commit_passes_when_its_workflows_did
    assert passed?
    refute passed?(runs: [])
    refute passed?(runs: green + [run_of('CI', nil, id: 2)])
    refute passed?(runs: green + [run_of('CodeQL', 'failure', id: 2)])
  end

  def test_skipped_pull_request_rules_pass
    runs = [run_of('CI', 'success'), run_of('PR rules', 'skipped'), run_of('CodeQL', 'success')]

    assert passed?(runs: runs, author: 'dependabot[bot]')
  end

  def test_only_the_release_pull_request_passes_without_codeql
    runs = [run_of('CI', 'success'), run_of('PR rules', 'skipped'), run_of('CodeQL', 'action_required')]

    assert passed?(runs: runs, author: Approvals::RELEASE_AUTHOR)
    refute passed?(runs: runs)
  end

  def test_a_failed_check_holds_the_approval_and_sonar_does_not
    refute passed?(checks: [check('CodeQL', 'failure', app: 'github-advanced-security')])
    assert passed?(checks: [check('SonarCloud Code Analysis', 'failure', app: 'sonarqubecloud')])
    assert passed?(checks: [check('Evaluate approvals', 'cancelled')])
    assert passed?(checks: [check('CI', 'cancelled'), check('CI', 'success', id: 2)])
  end

  def test_the_check_says_who_is_missing
    assert_equal 'success', Approvals.status([]).first
    assert_equal ['pending', 'Waiting for mockeca-review and maintainer'],
                 Approvals.status([Approvals::BOT, OWNER])
  end
end
