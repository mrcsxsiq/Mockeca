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

  def passed?(runs: green, checks: [])
    Approvals.passed?(runs: runs, checks: checks)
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

    assert passed?(runs: runs)
  end

  def test_codeql_has_to_have_run
    runs = [run_of('CI', 'success'), run_of('PR rules', 'success'), run_of('CodeQL', 'action_required')]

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

  OLD = '0' * 40
  NEW = '1' * 40

  def shown_for(commit, id: 1, user: Approvals::BOT)
    { 'id' => id, 'user' => user, 'body' => Approvals.picture_comment(repo: 'someone/project', head: commit) }
  end

  def pictures(comments, *reviews, head: NEW)
    lost, missing = Approvals.pictures(comments: comments, reviews: reviews, head: head)

    [lost.map { |comment, _commit, why| [comment['id'], why] }, missing]
  end

  def test_the_comment_of_an_approval_is_only_the_picture
    body = Approvals.picture_comment(repo: 'someone/project', head: NEW)
    picture = 'https://raw.githubusercontent.com/someone/project/HEAD/.github/review/approved.png'

    assert_match(/\A<!-- mockeca-approval #{NEW} -->\n<img src="#{picture}" [^<]*>\z/, body)
    assert_path_exists File.expand_path("../#{Approvals::PICTURE}", __dir__)
  end

  def test_an_approval_is_shown_once
    approval = review(Approvals::BOT, commit: NEW)

    assert_equal [[], true], pictures([], approval)
    assert_equal [[], false], pictures([shown_for(NEW)], approval)
  end

  def test_a_newer_commit_crosses_out_the_approval_of_the_older_one
    old = review(Approvals::BOT, state: 'DISMISSED', commit: OLD)

    assert_equal [[[1, 'a newer commit was pushed']], false], pictures([shown_for(OLD)], old)
    # Approved again: the old comment is crossed out and the new approval gets its own.
    assert_equal [[[1, 'a newer commit was pushed']], true],
                 pictures([shown_for(OLD)], old, review(Approvals::BOT, commit: NEW))
  end

  def test_a_dismissed_approval_is_crossed_out
    dismissed = review(Approvals::BOT, state: 'DISMISSED', commit: NEW)

    assert_equal [[[1, 'it was dismissed']], false], pictures([shown_for(NEW)], dismissed)
  end

  def test_only_the_comments_of_the_bot_that_still_show_are_touched
    crossed = { 'id' => 2, 'user' => Approvals::BOT,
               'body' => Approvals.lost_comment(repo: 'someone/project', commit: OLD, why: 'it was dismissed') }
    other = { 'id' => 3, 'user' => Approvals::BOT, 'body' => '## Coverage' }

    assert_equal [[], false], pictures([shown_for(OLD, user: 'stranger'), crossed, other])
  end

  def test_a_lost_approval_shows_the_picture_crossed_out
    body = Approvals.lost_comment(repo: 'someone/project', commit: OLD, why: 'a newer commit was pushed')

    assert_includes body, "/HEAD/#{Approvals::LOST_PICTURE}"
    refute_includes body, Approvals::PICTURE
    assert_includes body, 'Approval of `0000000` lost: a newer commit was pushed.'
    assert_path_exists File.expand_path("../#{Approvals::LOST_PICTURE}", __dir__)
  end
end
