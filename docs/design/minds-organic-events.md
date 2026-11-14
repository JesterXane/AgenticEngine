# Living Minds: organic events between NPCs (Phase 1 step 2d)

**Status: the approach is decided (Nov 13, `DECISIONS.md`, "organic events between NPCs: the approach"); nothing is built.** The owner took the proposal's approach (acts the villagers choose), all four kinds, both senses of "indirectly", and moods and unmet needs as what one villager sees of another, and asked for a second round of research into what could be done that games have not. That round is the last section. The owner's first brief (Nov 13, `DECISIONS.md`, "Living Minds Phase 1 step 2d"):

- What sets one off: "Research a solution to this without it being fully percentage or chance based and feel like it actually organically happens. Not scripted or just a percentage that a specific event occurs."
- Which kinds: "More kinds, listed by you".
- Whom it changes: "Should be those directly, indirectly, and those who witnessed it with varying degress based on how they were involved."
- It applies to the Phase 0 showcase too.

## What was read

Each was fetched on Nov 13. Three are PDFs the fetch tool could not turn into text, so their pages were rendered to images and read by agents that quoted them word for word with page numbers; I did not check every quote against its page myself.

| Source | What it is | Read |
|---|---|---|
| [Zubek, "Needs-Based AI"](https://robert.zubek.net/publications/Needs-based-AI-draft.pdf) (final draft of a Game Programming Gems 8 article) | The Sims' way of choosing actions | all 11 pages |
| [Evans and Short, "Versu: A Simulationist Storytelling System"](https://www.cs.uky.edu/~sgware/reading/papers/evans2014versu.pdf) (IEEE TCIAIG 6(2), 2014) | Autonomous characters in social situations | all 18 pages |
| [Johnson-Bey, Nelson and Mateas, "Exploring the Design Space of Social Physics Engines in Games"](https://www.kmjn.org/publications/SocialPhysics_ICIDS22.pdf) (ICIDS 2022) | A survey of twelve social simulations | all 19 pages |
| [Dwarf Fortress wiki, "Need"](https://dwarffortresswiki.org/index.php/DF2014:Need) (the v0.47 page) | Unmet needs and focus | the page |

**Not read, so not relied on:** the Prom Week blog post (the fetch failed on its certificate), a 10 MB eScholarship PDF about Comme il Faut or Ensemble (too large for the fetch tool), and the Dwarf Fortress wiki's "Stress" page (the site refused the request). What Comme il Faut and Ensemble do in detail is **not confirmed** beyond the survey's own sentences.

## What the sources say

**1. The characters choose; nothing outside them fires an event.**
- Versu, p. 113: "It is always the individual agent who decides what to do, using utility-based reactive action selection."
- Versu, p. 113, of the social situations that offer actions: "The practices never control the agents directly; they merely provide suggestions."
- Zubek, p. 2: "the smarts for picking the next action configure themselves automatically, based on the agent's situation as well as internal state".
- The survey, p. 12, on Prom Week: it "uses a rule-based system and scores different social games based on rules that define how much a character wants to perform the action".

**2. The choice is a score over the character's own state.**
- Zubek, p. 5: "Needs at low levels should be much more urgent than those at high levels", so each need is weighed by how unmet it is.
- Versu, p. 122: "Utility is computed by summing the satisfied desires."
- Versu, p. 122, on personality: "We wanted a more expressive system, in which there were an infinite number of personalities": characters differ in what they want.
- The survey, p. 12: "Utility methods score potential actions based on how well they benefit the character. They tend to consider multiple factors about the character's state, resulting in more believable behavior than strictly greedy action selection methods."

**3. How the final pick is made differs, and this is where chance comes in or stays out.**
- Versu, p. 118: agents "execute the highest scoring action", and p. 120: "we kept the simulator fully deterministic at all times."
- Zubek, p. 5 and 6, lists "Winner-takes-all" and "Weighted-random: do a random selection from the top n (eg. top 3) high-scoring advertisements, with probability proportional to score", and prefers the second: "a good compromise between having some predictability about what will happen, and not having the agent look unpleasantly deterministic."
- The survey, p. 12 and 13, names the method the owner does not want: "Weighted Random with Preconditions ... a random probability also determines if an action takes place. Talk of the Town and Kismet feature this form of action selection."

**4. What happened between two characters is kept, and later choices read it.**
- The survey, p. 9, on City of Gangsters: "NPC attitudes are a sum of the valence buffs for each event associated with a relationship."
- Versu, p. 123: "Characters remember the reason for these evaluations".
- The survey, p. 13: time can "decay relationship strength over periods of inactivity".

**5. Others are changed according to how they stand to it.**
- Versu, p. 123: "Characters acquire new evaluations of others when they see them performing actions, and interpret those actions in a particular light."
- Versu, p. 123, of the three ways a character comes by an opinion of another: one is "they can hear someone else's evaluation and decide to believe it."
- The survey, p. 9, on City of Gangsters: "if an NPC learns that the player took a transgressive action against one of the NPCs family members, they will be less likely to trade goods with them or offer favors."
- The survey, p. 9 and 10, on the game Gossip: a listener's opinion of the person talked about moves by how much the listener likes the speaker.
- The survey, p. 13: space can "delimit what actions are observable to third parties".

**6. Unmet needs change behaviour without any roll.**
- Zubek, p. 3: "Need values should decay over time, to simulate unattended needs getting increasingly worse and more urgent."
- Dwarf Fortress wiki: "needs that are unmet for long enough will cause stress, become bad thoughts, and increasingly damage the creature's focus".

**7. The costs the sources report.**
- Versu, p. 129: "tweaking the various desires (there are already over 300 desires in the system) so that the preferred action scores higher is a difficult and time-consuming tuning problem."
- Zubek, p. 10: "some of the tunable parameters have global effect, and are therefore very difficult to tune after the game has grown past a certain size."
- Versu, p. 125: different wants "can only produce significantly different behavior between agents if the range of available affordances, and the effect of those affordances, is sufficiently great."

## What this engine already has

My reading of `docs/spec/minds.md`, "The decision layer":
- A villager already chooses what to do the way the sources describe: every action on offer is scored from its drives (weighed by how unmet each is), its moods, its traits and its trust, affection and fear toward the target.
- Other villagers already offer an action (`talk`), so one villager acting on another is already a choice.
- The pick is a draw weighted by score at a low temperature (0.12 in the showcase's data), which is Zubek's weighted-random, not a chance that a named event occurs.

**What it lacks for organic events:**
- An action changes only its doer. Nothing it does reaches the villager it is done to.
- No action changes how one villager regards another.
- Nothing a villager does is seen by the others there.
- A villager's choice can't read the other's state (is she afraid, is he hungry) or what that villager did before.
- Gossip passes feelings about places and what is known, not opinions of people.

## The proposal (mine, for the owner to change)

**An organic event is an act one villager chooses to do to another, for reasons already in its mind.** No rule says "a quarrel happens with chance p". A villager quarrels the way it eats: because, as it is and with whom it is, that act scores highest.

**1. Acts between villagers are affordances, with three additions.**
- An act can change the one it is done to, not only its doer.
- An act can change the regard each of the two has for the other.
- An act's appeal can read the other's state and the doer's memory of what that villager did.

**2. Reasons build up in state the mind already keeps.** Unmet drives, moods, traits, regard, and memories. An act between two villagers lays down a memory in each that names the other, which fades like any memory. So a wrong is remembered, raises the pull of a quarrel or of keeping away, and is forgotten in time.

**3. Whom it changes, by how they stand to it** (the owner's three circles):
- **Directly:** the doer and the one it is done to. The act's own effects, in full.
- **Witnesses:** everyone else in the region sees it as an event. A smaller change to mood, a memory, and a change in their regard for the doer.
- **Indirectly:** those tied to either of the two. A witness's change is scaled by its affection for the one it was done to, so a friend of the wronged takes it hardest and may take it up with the doer. Those who weren't there can hear of it: opinions of people would pass in talk, weighed by trust in the speaker, as feelings about places do now.

**4. The kinds** (my list; each is a choice with its reasons, and each needs numbers from the owner):

| Kind | Chosen when | What it does |
|---|---|---|
| Comfort | the other is afraid, the doer likes them and is calmer | lowers the other's fear; warms both |
| Share food | the other is hungry, the doer likes them and is fed | costs the doer some food, feeds the other; the other's trust and affection rise |
| Quarrel | the doer distrusts or resents the other, or the other wronged someone the doer likes, and the doer is out of sorts (unmet drives, fear, little cheer) | both lose cheer; trust and affection fall both ways; witnesses are uneasy |
| Make up | the two have quarrelled, the doer still likes the other and has calmed | restores part of what the quarrel took |

Left out, with my reason: a theft or a fight needs property or injury, which the village doesn't model; a snub needs no act, since low affection already lowers the pull of talking; a warning is gossip.

**5. What it costs.**
- **Tuning.** Both Versu and Zubek report it as the hard part. The harness is the tool for it, and the numbers start as proposals.
- **The showcase changes again**, and is re-rendered and re-reviewed.
- **Size.** It is several builds: what one villager can see of another; acts that reach their target and change regard; the event others witness; memories that name a person; and opinions of people passing in talk.

## Questions for the owner

1. Is "an act a villager chooses" the approach, or should something else set events off?
2. Which of the four kinds does Phase 1 build?
3. What does "indirectly" cover: those tied to the two who see it, those who hear of it later, or both?
4. What can one villager see of another: its moods and unmet needs, or nothing?

## Second round: what could be done that games have not (Nov 13)

The owner's words: "I also want you to not just look at what has ben done by different game but also what theoretically can be done that has not yet in the NPC interaction space."

**How to read this section.** Each idea below is mine. Each rests on a theory of how people behave, and the theory is cited from the Wikipedia page for it, fetched Nov 13 (several of those pages were only partly read word for word, and three carry Wikipedia's own warnings about sourcing). **Whether any game has done one of these is not confirmed:** I can only say whether the survey of twelve systems I read describes it. Each fits the approach now decided: it changes what a villager wants to do or how an act lands, and nothing rolls for an event.

| # | Idea | The theory it rests on | What it would look like in the village | In the survey I read? | What it needs |
|---|---|---|---|---|---|
| 1 | **Excusing.** An act is read by why it seems to have been done | [Attribution](https://en.wikipedia.org/wiki/Attribution_(psychology)): people judge whether causes are internal or external (Heider 1958; Kelley) | Walter snaps at Hugh while visibly hungry and frightened: those who see it blame the day, and think little less of him. The same words from a calm, fed Walter cost him far more regard | Versu lets a character choose how to interpret an act; none of the twelve ties it to the doer's visible state | The doer's visible state at the moment, which is now decided to be seen |
| 2 | **Favours owed.** A kindness leaves something to repay | [Norm of reciprocity](https://en.wikipedia.org/wiki/Norm_of_reciprocity): it "requires that people repay in kind what others have done for them" (Gouldner 1960) | Fed by Alice last week, Bess is drawn to feed or comfort Alice when Alice needs it. A giver whose kindness is never returned cools | City of Gangsters has favour points the player spends; not between NPCs | Memories that name a person and an act, read by the appeal |
| 3 | **Envy and pity.** Seeing another better or worse off moves a villager | [Social comparison](https://en.wikipedia.org/wiki/Social_comparison_theory): people evaluate themselves against others (Festinger 1954) | A hungry, tired villager beside a fed, cheerful one loses cheer and resents; a comfortable one beside a wretched one is drawn to help, or by trait, to look away | Not described | What is seen of another's moods and needs |
| 4 | **Taking sides and making peace.** A friend of two who have fallen out is under strain | [Balance theory](https://en.wikipedia.org/wiki/Balance_theory): a triad is balanced with "three positive links or two negatives with one positive" (Heider 1946; Cartwright and Harary 1956) | After Walter and Hugh quarrel, Alice, who likes both, either cools toward one or tries to bring them together: a fifth act, mediate. Friends of one side close ranks; factions form | Not described | The relationships each mind already holds; one new act |
| 5 | **Moods catch.** Fear and cheer pass between people without a word | [Emotional contagion](https://en.wikipedia.org/wiki/Emotional_contagion): "the tendency to automatically mimic and synchronize expressions, vocalizations, postures, and movements" (Hatfield, Cacioppo and Rapson 1993) | A frightened crowd frightens a newcomer who saw no wolf. A fair's cheer lifts those who only pass through. Calm company steadies | Not described (the survey's opinion clustering is about beliefs) | What is seen of others' moods; a pull toward the moods of those near, more for those one likes |
| 6 | **Joining in.** Each villager has its own point at which it does what others are doing | [Threshold models](https://en.wikipedia.org/wiki/Threshold_model): a threshold is "the number or proportion of others who must make one decision before a given actor does so" (Granovetter) | Two leave the mill in fear, then five, then everyone. A quarrel draws in the first hothead, then others, and is a brawl; a few gather on the green and a gathering forms. Nobody scripted the crowd | Not described | Counting who nearby is doing what, in the appeal; the traits already have a "swayed" rate |
| 7 | **Rumour that bends as it travels.** What is told of a person loses detail and takes the teller's slant | [Rumor](https://en.wikipedia.org/wiki/Rumor): leveling is "the loss of detail during the transmission process", and assimilation "a distortion ... as a result of subconscious motivations" (Allport and Postman 1947) | "Walter snapped at Hugh, hungry" becomes "Walter is a brute" three tellings on, and worse among those who already disliked him. A villager can be wronged by talk | The game Gossip passes opinions of people; none of the twelve bends them in passing | Opinions of people passing in talk (decided), pulled toward what the hearer already thought |
| 8 | **What each believes about the others.** A villager acts on what it last saw or heard, which may be out of date or false | [Theory of mind](https://en.wikipedia.org/wiki/Theory_of_mind): "the ability to attribute mental states such as beliefs, intentions, emotions, desires and knowledge to oneself and others" (Premack and Woodruff 1978) | Bess still tiptoes round Hugh a day after his temper cooled. Someone is comforted who no longer needs it. Misunderstandings last until the two meet | PsychSim, a research system, models beliefs about beliefs; Versu's authors say they could not, for memory | A remembered state for each person a mind holds a relationship with: more bytes in every mind |
| 9 | **An event matters by what is at stake.** The same event lands by what it means for one's own needs | [Appraisal theory](https://en.wikipedia.org/wiki/Appraisal_theory): "emotions are extracted from our evaluations" of events (Arnold; Lazarus) | A wolf at the mill frightens those who work and eat there more than a villager who never goes | Not described | How much a place does for a villager's needs, which journeys already work out as hope |
| 10 | **Standing.** Villagers help those known to help | [Indirect reciprocity](https://en.wikipedia.org/wiki/Reciprocity_(evolution)): "Reputation allows evolution of cooperation by indirect reciprocity" (Nowak and Sigmund 1998) | The generous are fed when hungry; the mean are left. A village settles into a level of kindness nobody set, and the harness can measure it | Not described between NPCs | Opinions of people passing in talk (decided); kindness reading the other's standing |

**Decided Nov 13** (`DECISIONS.md`, "organic events: what else goes in"): the owner took ideas 1 to 8 and 10, all eight offered, and 9 was not offered. What follows was my recommendation before that answer.

**What I would build with the four kinds, and why:** 1, 2, 3, 5 and 6 are each one more term in how an act is scored or lands, they use state that is already decided to exist, and together they are what makes the same quarrel play out differently each time. 4 adds one act and gives the owner's "indirectly" something to do. 7 and 10 come almost free once opinions of people pass in talk. **What I would leave:** 8 costs memory in every mind and belongs with the design spec's later phases; 9 changes how every event lands, the wolf included, and so changes the showcase's numbers a third time.

**Not looked at:** promises and plans made between two villagers, which need the planner the design spec puts in Phase 3; habits and rituals; and anything about speech, which is Phase 4.
