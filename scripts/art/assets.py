"""Every asset by file name: `ASSETS[name](low)` returns a filled Kit."""

from fort import gatehouse, great, keep_ayyubid, keep_crusader, tiles, towers, walls
from landmarks import city, ruins, sites, states
from landmarks import great as realm
from town import civic, food, industry, war

ASSETS = {
    "keep_crusader": keep_crusader.build,
    "keep_ayyubid": keep_ayyubid.build,
}
for module in (gatehouse, great, tiles, towers, walls, civic, food, industry, war, city, realm, sites, states, ruins):
    ASSETS.update(module.BUILDERS)
