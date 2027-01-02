# frozen_string_literal: true

# Run by the Approvals workflow. For each open pull request into main or develop: drops the approvals of older
# commits, lets the review bot approve what passed, publishes the check "Approvals" on the last commit and
# keeps the comments that show the approvals.
# With DRY_RUN set it changes nothing and only says what it would do.

require 'json'
require 'open3'
require_relative 'approvals'

REPO = ENV.fetch('GH_REPO')
OWNER = ENV.fetch('OWNER')
DRY_RUN = ENV.key?('DRY_RUN')
CONTEXT = 'Approvals'

def gh(*args, token: nil)
  out, err, status = Open3.capture3(token ? { 'GH_TOKEN' => token } : {}, 'gh', 'api', *args)
  raise "gh api #{args.first}: #{err.strip}" unless status.success?

  out
end

def get(path)
  JSON.parse(gh(path))
end

def change(what, *args, token: nil)
  puts "  #{what}#{' (dry run)' if DRY_RUN}"
  gh(*args, token: token) unless DRY_RUN
end

def reviews_of(number)
  pages = JSON.parse(gh("repos/#{REPO}/pulls/#{number}/reviews?per_page=100", '--paginate', '--slurp'))
  pages.flatten(1).map do |review|
    { 'id' => review['id'], 'user' => review.dig('user', 'login'), 'state' => review['state'],
      'commit_id' => review['commit_id'] }
  end
end

def passed?(head)
  runs = get("repos/#{REPO}/actions/runs?head_sha=#{head}&per_page=100")['workflow_runs']
  checks = get("repos/#{REPO}/commits/#{head}/check-runs?per_page=100")['check_runs'].map do |check|
    check.slice('id', 'name', 'conclusion').merge('app' => check.dig('app', 'slug'))
  end
  Approvals.passed?(runs: runs, checks: checks)
end

def open_threads?(number)
  owner, name = REPO.split('/')
  query = 'query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){' \
          'pullRequest(number:$number){reviewThreads(first:100){pageInfo{hasNextPage} nodes{isResolved}}}}}'
  out = gh('graphql', '-f', "query=#{query}", '-f', "owner=#{owner}", '-f', "name=#{name}", '-F',
           "number=#{number}")
  threads = JSON.parse(out).dig('data', 'repository', 'pullRequest', 'reviewThreads')
  threads.dig('pageInfo', 'hasNextPage') || threads['nodes'].any? { |thread| !thread['isResolved'] }
end

def dismiss_stale(number, reviews, head)
  Approvals.stale(reviews: reviews, owner: OWNER, head: head).each do |review|
    change("dismiss the approval of #{review['user']}", '-X', 'PUT',
           "repos/#{REPO}/pulls/#{number}/reviews/#{review['id']}/dismissals",
           '-f', 'message=A newer commit was pushed.', '-f', 'event=DISMISS')
    review['state'] = 'DISMISSED'
  end
end

def approve(number, reviews, head)
  change('approve as the review bot', '-X', 'POST', "repos/#{REPO}/pulls/#{number}/reviews",
         '-f', 'event=APPROVE', '-f', "commit_id=#{head}",
         '-f', "body=The checks passed and no thread is open at #{head[0, 7]}.",
         token: ENV.fetch('REVIEW_TOKEN', nil))
  reviews << { 'user' => Approvals::BOT, 'state' => 'APPROVED', 'commit_id' => head }
end

def comments_of(number)
  pages = JSON.parse(gh("repos/#{REPO}/issues/#{number}/comments?per_page=100", '--paginate', '--slurp'))
  pages.flatten(1).map do |comment|
    { 'id' => comment['id'], 'user' => comment.dig('user', 'login'), 'body' => comment['body'] }
  end
end

# Each approval of the review bot has a comment with the picture. The one of an approval that is
# gone gets the picture crossed out; it is never removed.
def show_approval(number, reviews, head)
  lost, missing = Approvals.pictures(comments: comments_of(number), reviews: reviews, head: head)
  lost.each do |comment, commit, why|
    change("cross out the picture of the approval of #{commit[0, 7]}", '-X', 'PATCH',
           "repos/#{REPO}/issues/comments/#{comment['id']}",
           '-f', "body=#{Approvals.lost_comment(repo: REPO, commit: commit, why: why)}",
           token: ENV.fetch('REVIEW_TOKEN', nil))
  end
  return unless missing

  change('comment with the picture of the approval', '-X', 'POST', "repos/#{REPO}/issues/#{number}/comments",
         '-f', "body=#{Approvals.picture_comment(repo: REPO, head: head)}", token: ENV.fetch('REVIEW_TOKEN', nil))
end

def publish(head, state, description)
  current = get("repos/#{REPO}/commits/#{head}/statuses?per_page=100").find { |s| s['context'] == CONTEXT }
  return if current && current['state'] == state && current['description'] == description

  change("set #{CONTEXT} to #{state}", '-X', 'POST', "repos/#{REPO}/statuses/#{head}",
         '-f', "context=#{CONTEXT}", '-f', "state=#{state}", '-f', "description=#{description}")
end

def evaluate(pull)
  number = pull['number']
  head = pull.dig('head', 'sha')
  author = pull.dig('user', 'login')
  reviews = reviews_of(number)
  dismiss_stale(number, reviews, head)

  if !pull['draft'] && !Approvals.approved?(reviews, Approvals::BOT, head) &&
     passed?(head) && !open_threads?(number)
    approve(number, reviews, head)
  end

  state, description = Approvals.status(Approvals.missing(reviews: reviews, author: author, owner: OWNER,
                                                          head: head))
  publish(head, state, description)
  # Last, so that the check is set even if a comment cannot be written.
  show_approval(number, reviews, head)
  puts "##{number} #{head[0, 7]}: #{description}"
end

# One pull request that cannot be evaluated does not hold back the others.
failed = false
pulls = get("repos/#{REPO}/pulls?state=open&per_page=100")
pulls.select { |pull| %w[main develop].include?(pull.dig('base', 'ref')) }.each do |pull|
  evaluate(pull)
rescue StandardError => e
  warn "##{pull['number']}: #{e.message}"
  failed = true
end
exit(failed ? 1 : 0)
