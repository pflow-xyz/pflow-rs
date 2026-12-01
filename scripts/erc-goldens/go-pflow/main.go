// erc-goldens writes go-pflow's Solidity output for the erc example schemas
// and the codegen_test schemas, plus each schema's JSON.
package main

import (
	"encoding/json"
	"os"
	"path/filepath"

	"github.com/pflow-xyz/go-pflow/codegen/solidity"
	"github.com/pflow-xyz/go-pflow/tokenmodel"
	"github.com/pflow-xyz/go-pflow/tokenmodel/dsl"
)

func main() {
	out := os.Args[1]
	os.MkdirAll(out, 0o755)
	schemas := map[string]*tokenmodel.Schema{
		"ERC20Token":   NewERC020("ERC20Token"),
		"ERC721Token":  NewERC721("ERC721Token"),
		"ERC1155Token": NewERC1155("ERC1155Token"),
		"TestToken": dsl.Build("TestToken").
			Version("ERC-020:1.0.0").
			Data("balances", "map[address]uint256").Exported().
			Data("allowances", "map[address]map[address]uint256").Exported().
			Data("totalSupply", "uint256").Exported().
			Action("transfer").Guard("balances[from] >= amount && to != address(0)").
			Action("approve").
			Action("transferFrom").Guard("balances[from] >= amount && allowances[from][caller] >= amount && to != address(0)").
			Action("mint").
			Action("burn").Guard("balances[from] >= amount").
			Flow("balances", "transfer").Keys("from").
			Flow("transfer", "balances").Keys("to").
			Flow("allowances", "approve").Keys("owner", "spender").
			Flow("approve", "allowances").Keys("owner", "spender").
			Flow("balances", "transferFrom").Keys("from").
			Flow("transferFrom", "balances").Keys("to").
			Flow("allowances", "transferFrom").Keys("from", "caller").
			Flow("mint", "balances").Keys("to").
			Flow("mint", "totalSupply").
			Flow("balances", "burn").Keys("from").
			Flow("totalSupply", "burn").
			Constraint("conservation", "sum(balances) == totalSupply").
			MustSchema(),
		"Counter": dsl.Build("Counter").
			Version("1.0.0").
			Token("count").Initial(100).Exported().
			Action("increment").
			Action("decrement").Guard("count > 0").
			Flow("increment", "count").
			Flow("count", "decrement").
			MustSchema(),
	}
	for name, s := range schemas {
		os.WriteFile(filepath.Join(out, name+".sol"), []byte(solidity.Generate(s)), 0o644)
		j, _ := json.MarshalIndent(s, "", "  ")
		os.WriteFile(filepath.Join(out, name+".schema.json"), append(j, '\n'), 0o644)
	}
}
