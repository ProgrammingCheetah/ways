<script>
  import Action from './Action.svelte';
  import { answer, proposalOf, recommendedOf } from './controls.js';

  // A question to rule on: accept what it proposes, or edit the answer and send that. An escalated
  // question opens with its field already filled with the recommended answer, sent as it stands or
  // changed (design 0.6.2, D19).
  let { project, question } = $props();

  const escalation = $derived(question.escalation ?? null);
  const recommended = $derived(recommendedOf(question));
  const proposal = $derived(proposalOf(question.text));
  let editing = $state(false);
  // The Engineer's own text; until they type, an escalated question's field shows its recommendation.
  let typed = $state(null);
  let draft = $state('');

  function edit() {
    draft = proposal ?? '';
    editing = true;
  }
</script>

<div class="answer" data-testid="answer-control">
  {#if recommended !== null}
    <p class="proposal" data-testid="escalation">
      Escalated by {escalation.by}: {escalation.reason}
    </p>
    <label class="ruling">
      Your answer
      <textarea
        rows="3"
        bind:value={() => typed ?? recommended, (value) => (typed = value)}
        data-testid="answer-text"
      ></textarea>
    </label>
    <Action
      label="Send my answer"
      testid="answer-send"
      act={() => answer(project, question.number, typed ?? recommended)}
    />
  {:else}
    {#if proposal}
      <p class="proposal" data-testid="proposal">It proposes: {proposal}</p>
      <Action
        label="Accept"
        testid="answer-accept"
        act={() => answer(project, question.number, proposal)}
      />
    {:else}
      <p class="proposal">It proposes no answer; give yours.</p>
    {/if}
    {#if editing || !proposal}
      <label class="ruling">
        Your answer
        <textarea rows="3" bind:value={draft} data-testid="answer-text"></textarea>
      </label>
      <Action
        label="Send my answer"
        testid="answer-send"
        act={() => answer(project, question.number, draft)}
      />
    {:else}
      <button type="button" class="control" data-testid="answer-edit" onclick={edit}>Edit</button>
    {/if}
  {/if}
</div>
