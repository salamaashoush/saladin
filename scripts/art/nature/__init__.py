from .field import FIELD
from .rocks import ROCKS
from .trees import PLANTS
from .yields import YIELDS

# name: (builder, how many detail levels)
NATURE = {**PLANTS, **ROCKS, **FIELD, **YIELDS}
