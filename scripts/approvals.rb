# frozen_string_literal: true

# Who has to approve a pull request and when the review bot may do it, kept apart from the calls to
# GitHub so that it can be tested.
module Approvals
  BOT = 'mockeca-review[bot]'
  # The release workflow opens its pull request with the workflow token.
  RELEASE_AUTHOR = 'github-actions[bot]'
  DECISIVE = %w[APPROVED CHANGES_REQUESTED DISMISSED].freeze
  FAILED = %w[failure cancelled timed_out].freeze
  # Sonar only informs, so its checks are not among these.
  CHECK_APPS = %w[github-actions github-advanced-security].freeze
  # The jobs of this mechanism say nothing about the code.
  OWN_CHECKS = ['Evaluate approvals', 'Note the review'].freeze

  # The logins whose approval a pull request needs. Nobody can approve their own.
  def self.required(author:, owner:)
    author == owner ? [BOT] : [BOT, owner]
  end

  # The required logins that have not approved this commit.
  def self.missing(reviews:, author:, owner:, head:)
    required(author: author, owner: owner).reject { |login| approved?(reviews, login, head) }
  end

  # +reviews+ are oldest first. A comment does not take an approval back; a later decision does.
  def self.approved?(reviews, login, head)
    last = reviews.select { |review| review['user'] == login && DECISIVE.include?(review['state']) }.last
    !last.nil? && last['state'] == 'APPROVED' && last['commit_id'] == head
  end

  # Approvals of an older commit, to dismiss so that the page shows them as gone.
  def self.stale(reviews:, owner:, head:)
    reviews.select do |review|
      review['state'] == 'APPROVED' && review['commit_id'] != head && [BOT, owner].include?(review['user'])
    end
  end

  # Whether the commit passed. +runs+ are its workflow runs and +checks+ its check runs.
  def self.passed?(runs:, checks:, author:)
    last = latest(runs.reject { |run| run['conclusion'] == 'action_required' })
    return false unless last.dig('CI', 'conclusion') == 'success'
    return false unless %w[success skipped].include?(last.dig('PR rules', 'conclusion'))
    return false unless codeql_passed?(last['CodeQL'], author)

    latest(checks.select { |check| CHECK_APPS.include?(check['app']) })
      .except(*OWN_CHECKS)
      .none? { |_name, check| FAILED.include?(check['conclusion']) }
  end

  # CodeQL waits for a person on the release pull request, which only holds the version and changelog.
  def self.codeql_passed?(run, author)
    return author == RELEASE_AUTHOR if run.nil?

    run['conclusion'] == 'success'
  end

  # The newest of each name.
  def self.latest(items)
    items.sort_by { |item| item['id'] }.to_h { |item| [item['name'], item] }
  end

  # The state and text of the check "Approvals".
  def self.status(missing)
    return ['success', 'This commit has the approvals it needs'] if missing.empty?

    ['pending', "Waiting for #{missing.map { |login| login.delete_suffix('[bot]') }.join(' and ')}"]
  end
end
