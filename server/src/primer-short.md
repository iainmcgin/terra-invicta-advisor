Rules that matter in almost every answer (game 1.0.65, default settings).

1. A chance from evaluate_mission includes every bonus, also that of the spend beside it. An even contest is 50%, +1 is 61%, +5 is 86%, +10 is 96%, -5 is 14%.
2. Each further +1 from spending costs twice as much, usually up to 7 steps. Missions with a fixed cost or none always succeed.
3. The chance is worked out again when it resolves, so it can change. Order: Defend Interests, Inspire, Protect; missions against councilors, orgs and projects; Crackdown, Coup, Public Campaign, unrest missions; Set National Policy; Purge and Control Nation. Within a group after the first, higher chances go first across all factions.
4. On a control point, defended means +10 for the defence against Purge and Crackdown (50% becomes 4%). It expires. A successful Crackdown ends it and sets benefits_disabled: no income for the owner, 10 less defence against Purge, and no national policy if it is the executive.
5. The executive control point is needed to set national policy. Only a faction that holds a control point in that nation can target it, unless the nation has just one.
6. Each control point uses the `control_point_cost` of its nation. Above capacity (`control_point_budget`) the player loses Influence, faster and faster, and rivals take the player's control points more easily.
7. Unrest, cohesion and democracy run from 0 to 10. Unrest is bad: above 2 it cuts the investment points, and it cuts research at any level. Cohesion of 5 is best for research, but higher cohesion lowers unrest. Lower inequality is better.
8. Investment points (`get_nation`) pay for national priorities. They grow with GDP, but more slowly, and are split equally between the 1 to 6 control points.
9. Mission control is a limit, not a stock: compare used with capacity. Above capacity the player's habs are easier to take, and with none free no new hab can be founded.
10. Research cannot be stored. All factions share the global techs, and the largest contributor picks the next one. Finishing the techs behind a project gives only a chance to unlock it. A replaced project is paused and keeps its progress.
11. A fleet's delta-v is that of its weakest ship. Threat lights are an estimate and can be wrong.
