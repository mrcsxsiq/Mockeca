# frozen_string_literal: true

# Who has to approve a pull request and when the review bot may do it, kept apart from the calls to
# GitHub so that it can be tested.
module Approvals
  BOT = 'mockeca-review[bot]'
  DECISIVE = %w[APPROVED CHANGES_REQUESTED DISMISSED].freeze
  FAILED = %w[failure cancelled timed_out].freeze
  # Sonar only informs, so its checks are not among these.
  CHECK_APPS = %w[github-actions github-advanced-security].freeze
  # The jobs of this mechanism say nothing about the code.
  OWN_CHECKS = ['Evaluate approvals', 'Note the review'].freeze
  # Shown with each approval of the review bot, in a comment of its own.
  PICTURE = '.github/review/approved.png'
  # What takes its place when the approval is gone.
  LOST_PICTURE = '.github/review/approval-lost.png'
  # How that comment is found again. The page does not show it.
  MARK = /\A<!-- mockeca-approval (\h{40}) -->/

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
  def self.passed?(runs:, checks:)
    last = latest(runs.reject { |run| run['conclusion'] == 'action_required' })
    return false unless last.dig('CI', 'conclusion') == 'success'
    return false unless %w[success skipped].include?(last.dig('PR rules', 'conclusion'))
    return false unless last.dig('CodeQL', 'conclusion') == 'success'

    latest(checks.select { |check| CHECK_APPS.include?(check['app']) })
      .except(*OWN_CHECKS)
      .none? { |_name, check| FAILED.include?(check['conclusion']) }
  end

  # The newest of each name.
  def self.latest(items)
    items.sort_by { |item| item['id'] }.to_h { |item| [item['name'], item] }
  end

  # The comment that shows an approval: only the picture, and a hidden mark with the commit.
  def self.picture_comment(repo:, head:)
    "<!-- mockeca-approval #{head} -->\n#{picture(repo, PICTURE, 'PR approved. LGTM')}"
  end

  # What that comment becomes once the approval is gone: the picture in grey and crossed out.
  def self.lost_comment(repo:, commit:, why:)
    "<!-- mockeca-approval-lost #{commit} -->\n" \
      "#{picture(repo, LOST_PICTURE, 'Approval lost')}\n\n" \
      "Approval of `#{commit[0, 7]}` lost: #{why}."
  end

  # A picture is read from the default branch.
  def self.picture(repo, path, text)
    url = "https://raw.githubusercontent.com/#{repo}/HEAD/#{path}"

    "<img src=\"#{url}\" width=\"600\" alt=\"#{text}\">"
  end

  # The comments of the bot that still show an approval, each with its commit. A mark that anyone
  # else wrote is not ours to touch.
  def self.shown(comments)
    comments.filter_map do |comment|
      commit = comment['user'] == BOT && comment['body'].to_s[MARK, 1]
      [comment, commit] if commit
    end
  end

  # What to do with the comments after a look at a pull request: the ones to cross out, each with
  # its commit and why, and whether the approval of +head+ still has to be shown.
  def self.pictures(comments:, reviews:, head:)
    shown = shown(comments)
    approved = approved?(reviews, BOT, head)
    lost = shown.reject { |_comment, commit| approved && commit == head }.map do |comment, commit|
      [comment, commit, commit == head ? 'it was dismissed' : 'a newer commit was pushed']
    end

    [lost, approved && shown.none? { |_comment, commit| commit == head }]
  end

  # The state and text of the check "Approvals".
  def self.status(missing)
    return ['success', 'This commit has the approvals it needs'] if missing.empty?

    ['pending', "Waiting for #{missing.map { |login| login.delete_suffix('[bot]') }.join(' and ')}"]
  end
end
